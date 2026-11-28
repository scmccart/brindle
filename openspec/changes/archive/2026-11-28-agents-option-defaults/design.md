# Design

## Context

See proposal.md for why. Facts this design rests on, from main at ecd51ab9 (after the agent review's remediation, changes 1 to 7) and the captured agent traffic:

- **The server already keeps and sets options** (`agents-commands`). `acp/reduce/options.rs` holds the bounded `SessionOption` list in the transcript and each option's opaque `OptionKey` in `AgentSession::keys`; `Step::set_option` checks a client's `AGENT_SET_OPTION` against the held list (`NoSuchSessionOption`, `ChoiceNotOffered`, `OptionBusy`, `NotReady` outside `Phase::Ready`) and sends the dialect's request with `rpc::Purpose::SetOption`, which isn't checkpointed; `Step::option_set` reads the answer (a whole list for `session/set_config_option`, `{}` for `session/set_mode` and `session/set_model`) or turns the agent's error into the notice "the agent didn't change NAME to SHOWN: WHY".
- **The start sequence** is `acp/reduce/lifecycle.rs`: `created` (the answer to `session/new`, reached only from `Start::New`, which a choosing session's "New conversation" also takes) and `continued` (`session/resume` or `session/load`) both end in `ready`, which emits the `Conversation`, the start's options (`offer_options`, `Compare::Kept`), the start's notice, then `Phase::Ready` and `AgentState::Ready`, marking `Moment::Started`. A login demanded by `session/new` waits in `Phase::LoginRequired` with `AfterLogin::Start(Start::New)` and makes `session/new` again after the login.
- **A first prompt is the client's.** `brindle agent -p` keeps its prompt in the zone's model (`FirstPrompt`, `src/agent/model/ledger.rs`, `prompt.rs`), and sends it as `AGENT_PROMPT` once the transcript says `AgentState::Ready` and the session runs ("A launch's first prompt"). The reducer refuses a prompt in every phase but `Ready` (`Step::readiness`).
- **`SPAWN_AGENT`** (`remote-protocol/src/client.rs`) is JSON with optional fields (`profile`, `conversation`, `start`), all `#[serde(default)]`, so a field is additive. Client protocol 4 and checkpoint format 2 are unreleased (v0.3.0, the latest tag, predates the terminal server; `CHANGELOG.md` has nothing later), so both are amended in place.
- **The core** builds the session in `server/core/sessions.rs` from `SpawnRequest::Agent` (`Agent::new`, `::choosing`, `::continuing` in `server/core/agents.rs`), after `policy::agent_spawn_refusal` (pure) in `Core::client_spawn_agent`.
- **The checkpoint** (`acp/checkpoint/state.rs`) writes the phase as an object and `rpc.outgoing` as `[id, purpose name]` pairs, leaving out the purposes that aren't checkpointed (`List`, `SetOption`); small bounded state fields (`lists`, `chose`, `option_keys`, `modes`) are written whole in every record and left out when empty (`agents-checkpoint-deltas` decision 4).
- **What real agents offer** (`remote-agent/tests/fixtures/acp/*.log`, and `origin/capture/set-model`):

  | Agent | Model option | Thinking option | Mode option | Other |
  | --- | --- | --- | --- | --- |
  | claude-agent-acp 0.112 | `model` "Model", values `opus`, `sonnet`, `haiku`, … | `effort` "Effort", category `thought_level` | `mode` "Mode", values `default` ("Manual"), `acceptEdits`, `plan`, `auto`, `bypassPermissions` | `fast` "Fast mode", category `speed`, a select of `off`/`on` |
  | codex-acp 2.12 | `model`, values `gpt-6-luna`, … | `reasoning_effort` "Reasoning effort", `thought_level` | `mode`, values `read-only`, `workspace-write`, `agent` ("Auto review"), `agent-full-access` | `collaboration_mode` (`default`, `plan`) |
  | copilot 1.0.115 | `model` (`auto`) | none | `mode`, values are URLs (`https://agentclientprotocol.com/protocol/session-modes#plan`, name "Plan") | `allow_all`, category `permissions`, `off`/`on` |
  | antigravity 1.5.16 | `model`, values `gemini-4-hydrogen`, … | `thought_level` "Thinking Level" | `mode` (`default`, `accept-edits`, `plan`) | |
  | claude-code-acp 0.16.2 | made from its `models` list (`default`, `sonnet`, `haiku`) | none | made from its `modes` (`default`, `acceptEdits`, `plan`, `dontAsk`, `bypassPermissions`) | |

  So the same setting has the same *category* everywhere but different ids (`effort`, `reasoning_effort`, `thought_level`), and one agent's values (Copilot's modes) are only reachable by name. Setting the model resets other options: Claude's answer to a model set changes `effort` and drops `fast`, Codex's and Antigravity's `config_option_update` after `session/set_model` change their thinking level. claude-code-acp answers `session/set_model` with `{}` for an id it doesn't list and then fails the next prompt (`-32603`), so only listed values may be sent, which `set_option`'s checks already ensure. No capture holds a `session/load` or `session/resume` answer, so none shows whether a continued conversation keeps the values it was set to.

## Goals / Non-Goals

**Goals:** an agent profile names starting values for its agent's options once, in words that work across agents (`mode = "plan"`, `model = "sonnet"`); every new conversation of that profile starts with them, set by the server before the agent is shown ready, so a `-p` first prompt runs with them and no Brindle needs to be attached; a value the agent doesn't offer is said in the conversation and never blocks the start.

**Non-Goals:** remembering the last choice per profile (proposal-only `agents-option-memory`); starting values on `brindle agent`'s command line (proposal-only `agents-option-flags`); editing agent profiles in the settings dialog (proposal-only `settings-agent-profiles`); applying values to a continued conversation; a timeout of the start. No new transcript event, no new client message, no new dump line.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `StartingOption`, `StartingValue`, `SpawnAgent::options`, `MAX_STARTING_OPTIONS`, `MAX_STARTING_TEXT` | wire, shared contract | `brindle-remote-protocol`, `remote-protocol/src/client.rs` (and `fuzz.rs`, `tests/transcripts.rs`) |
| Matching a starting value to an option and a choice (`resolve`), the order (`next_starting`), the notices' texts | pure | `brindle-remote-agent`, new `acp/reduce/starting.rs` |
| `Phase::Applying`, `Purpose::Starting`, the start sequence's apply step | pure | `acp/reduce/{lifecycle, mod, options}.rs`, `acp/rpc.rs` |
| `starting` and the applying phase in the checkpoint | pure | `acp/checkpoint/state.rs` |
| The spawn's refusal past the bounds | pure | `server/core/policy.rs` (`agent_spawn_refusal`) |
| Handing the values to the session | shell (loop handler) | `server/core/{agents, sessions}.rs` |
| The profile key `options` and its checks | pure (config parsing) | `brindle`, `src/config.rs` |
| The spawn request's `options` | pure | `src/agent/spawn.rs`, carried by `src/remote/local/connection.rs` |

The ACP version is never named outside `acp/v1/` (`ports R14`): the apply step sets each value through the existing `Request::SetOption` and the held `OptionKey`, and reads each answer through `Dialect::set_option_result`. No crate reference or closed dependency list changes (`ports R1`, `R3`).

## Decisions

Decisions 1 to 9 answer the proposal's nine open questions. Each was **decided by the implementer, flagged** for review: the brief asked for the smallest useful version.

### 1. The key: a table of option names to values, named by category first (Q1; decided by the implementer, flagged)

```toml
[[profiles]]
name = "Claude"
type = "agent"
command = "claude-agent-acp"
options = { mode = "plan", model = "sonnet", thought_level = "high", fast = true }
```

- `options` is a table on an agent profile. Each key names one option of the agent's, each value is a string or `true`/`false`.
- **A key names an option** (`resolve`, pure): when it is one of the category words `mode`, `model`, `model_config` or `thought_level` (ignoring ASCII case), the first option of that category; else the option whose id is the key; else the option whose name equals the key, ignoring case. So `mode`, `model` and `thought_level` work with every captured agent, `effort` and `reasoning_effort` reach Claude's and Codex's thinking option by id, and `"Fast mode"` reaches Claude's by name.
- *Why category first:* the category is the one name ACP gives the same setting across agents (the table above); ids differ (`effort`, `reasoning_effort`) and names are display text. *Alternatives:* ids only (no key works across agents), names only (display text an agent may reword or translate).
- *What the types rule out:* the wire's `StartingValue` is `Text { text }` or `Flag { on }`, never both; the config reads a value of any other TOML type (a number, an array) as an error, naming the profile and key.

### 2. What a value matches: the choice's value, else its name, ignoring case (Q2; decided by the implementer, flagged)

- For a select: the choice whose value equals the text; else the choice whose name equals it ignoring case; else the choice whose value equals it ignoring case. So Copilot's mode is `mode = "plan"` (its value is a URL, its name `Plan`), Claude's mode `"plan"` or `"Plan"`, its model `"sonnet"`.
- `true`/`false` on a select matches the choice whose value or name is `on`/`off` (also `true`/`false`), ignoring case: Claude's `fast` and Copilot's `allow_all`, which are selects of `on` and `off`, take `fast = true`.
- For a toggle (a boolean option): `true`/`false`, or the text `on`/`off`/`true`/`false` ignoring case.
- Matching happens on the server, against the options the agent holds at that moment (decision 4), so a value names what the agent offers *now*, after an earlier value changed the list.
- *Alternative:* exact values only, which can't reach Copilot's modes and makes users copy ids from the dump.

### 3. A value the agent doesn't offer: a warning notice in the conversation, and the start goes on (Q3; decided by the implementer, flagged)

- An option no key matches: `the profile's starting option "KEY" isn't one the agent offers`. A value that matches no choice: `the profile's starting value "VALUE" for NAME isn't one the agent offers`. The agent's own refusal of a set is the existing `the agent didn't change NAME to SHOWN: WHY`. Each is one warning notice in the session's log, which every client shows and a replay keeps, and the next value is tried.
- Never the config line: the config can't know what a given agent offers, and the same profile may run several agents' versions. The config line reports only what the config itself gets wrong (decision 10).
- The first prompt is never held back by a value that can't be set: once every value is set, refused or skipped, the agent is ready and the prompt goes.

### 4. Order with the first prompt: the server sets every value before the agent is ready (Q4; decided by the implementer, flagged)

- After `session/new` answers, the reducer emits the conversation and the agent's options as today, then, with starting values left, enters **`Phase::Applying`** instead of `Phase::Ready`: it sets one value at a time (`Purpose::Starting`), and once the last is answered or skipped it makes the agent ready (`Phase::Ready`, `AgentState::Ready`, `Moment::Started`). The agent stays `Starting` to clients meanwhile, so the zone says it is starting, and the client's first prompt, which waits for `Ready`, goes after the values: "inside the server" in the sense that the server decides when the agent is ready.
- While applying, a prompt or an `AGENT_SET_OPTION` is refused `NotReady` ("the agent isn't ready"), as before `session/new` answers.
- **The order** (`next_starting`, pure): values whose key names an option of category `model` first, since a model change resets other options in every agent that has a model option (Claude, Codex, Antigravity); the rest in the table's order, which Brindle reads sorted by key. Each value is matched against the options as the previous answer left them.
- A value naming the option's current value sends nothing.
- **How long:** as long as the agent takes, as for `session/new` or `authenticate`: no timeout. Every captured set was answered at once; a hung agent hangs its start whatever it was asked, and the zone says it is starting. *Alternative:* a timeout per set, which needs a deadline in the phase and on the checkpoint's clock, and only moves an agent that already doesn't answer onto its first prompt, which it won't answer either.
- **The mode notice applies:** a starting mode that differs from the agent's adds `Mode: NAME` (`agents-commands` decision 5), since it changes what the agent may do unasked; other categories add none. Applying compares with the held options (`Compare::Held`).

### 5. Who applies them: the server, from a field on `SPAWN_AGENT` (Q5; decided by the implementer, flagged)

- `SPAWN_AGENT` gains `options: Vec<StartingOption>` (left out when empty), each `{ "option": KEY, "value": {"kind": "text", "text": "plan"} | {"kind": "flag", "on": true} }`. The session keeps them (`AgentSession::starting`) until a conversation is ready.
- *Why the server:* a launch with no Brindle attached (a detach before the agent is ready, a Brindle crash) still gets them; the order with the first prompt is the server's single readiness, not a second client-side gate beside `FirstPrompt`'s; and a second client never sees a half-set session as ready. *Alternative:* Brindle sets them after `Ready` with `AGENT_SET_OPTION`: no wire change, but a first prompt would race them, a detached start would miss them, and the client would need its own queue behind `OptionBusy`.

### 6. What they apply to: new conversations only (Q6; decided by the implementer, flagged)

- Only a start by `session/new` applies them: a new tab, a choosing session's New conversation, and `session/new` made again after a login (the values aren't spent until a conversation is ready). A conversation continued by `session/resume` or `session/load` (Continue, `-c`, `-r`, a chosen conversation, a continue in a new session) doesn't: the user may have changed its values in it, and an agent that restores its conversation restores them too.
- The values are spent once any conversation of the session is ready: a continue's ready empties them unapplied, so a session's later restarts (all continues) never apply them.
- The captures hold no `session/load` or `session/resume` answer, so whether a continued conversation keeps its values is unproven; capture request 1 asks for it. Should it show an agent losing them, applying to continues is a later change (the session would keep the values instead of emptying them).

### 7. Remembering the last choice: not in this change (Q7; decided by the implementer, flagged)

A remembered choice needs a store written from a live session (Brindle's state directory, or the server's), and a rule for which wins over the profile's fixed values. It is the proposal-only change `agents-option-memory`. *Why not now:* not nearly free, and fixed values cover the scripted `-p` case the proposal starts from.

### 8. The command line: not in this change (Q8; decided by the implementer, flagged)

`brindle agent --option mode=plan` would need the command-line spec, its usage errors, and the hand-off to a running Brindle (the instance protocol) to carry the values. It is the proposal-only change `agents-option-flags`. A profile per setting covers it meanwhile.

### 9. The settings dialog: not in this change (Q9; decided by the implementer, flagged)

The dialog lists agent profiles and doesn't edit them (`agents-profiles`); editing them, options included, is the proposal-only change `settings-agent-profiles`. The dialog's config edits go through `toml_edit` (`src/config_edit.rs`), which keeps an agent profile's `options` untouched.

### 10. The config key's checks (`types R6`, `railway R10`)

- `Profile::options: BTreeMap<String, OptionSetting>`, `OptionSetting::{ Text(String), Flag(bool) }`, read by a hand-written `Deserialize` whose error reads "a string or true/false" (toml's error, which names the line and key rather than the profile).
- **Errors** (the config falls back to the defaults, as an agent profile without a command does): more than 32 entries, a key that is empty, or a key or text over 1 KiB or holding a control character; each names the profile.
- **A terminal profile with `options`** loads, and the config line says `profile "NAME": options is ignored: only an agent profile takes it` (a new `ConfigFinding::AgentOnly { key, profile }`), as a removed key's finding does.
- The bounds are the protocol's `MAX_STARTING_OPTIONS` (32, `MAX_OPTIONS`) and `MAX_STARTING_TEXT` (1 KiB, `MAX_OPTION_ID`), so whatever the config takes, the server takes.

### 11. The wire (`process R4`–`R6`)

- `SPAWN_AGENT`'s `options` is an additive optional field of client protocol 4, amended in place (unreleased). No message number is taken: client messages 25 to 30 stay with `agents-prompt-context`, `agents-prompt-images` and `agents-session-info`.
- **Versions that meet:** none released speaks protocol 4, so every peer is a development build. A dev core from before this change ignores the field (serde skips unknown fields in `SPAWN_AGENT`; `deny_unknown_fields` isn't set), so the agent starts with its own values; a dev Brindle from before sends none.
- **The server's check** (`policy::agent_spawn_refusal`, pure): more than `MAX_STARTING_OPTIONS`, or a key or text that is empty (a key), over `MAX_STARTING_TEXT` or holds a control character, refuses the spawn with an error naming the bound, before anything starts, as an empty command does. Brindle's config never sends one.
- **Transcript tests:** a new `remote-protocol/tests/fixtures/client-agent-starting-options.hex` (a spawn with three values, the start's events, a prompt refused while applying, then ready), none edited; the encoding's round trip and a refusal past the bound in `client.rs`'s tests; `fuzz.rs` builds `SpawnAgent` with options.

### 12. The reducer (`acp/reduce/`; `fcis R1`, `types R1`, `railway R1`)

```rust
// lifecycle.rs
Phase::Applying { session: String, greeting: Greeting, option: String, value: OptionValue }
// rpc.rs
Purpose::Starting
// starting.rs (pure)
enum Unmatched { NoOption { key: String }, NoChoice { key: String, name: String, value: String } }
fn resolve(options: &[SessionOption], wanted: &StartingOption) -> Result<(String, OptionValue), Unmatched>
fn next_starting(options: &[SessionOption], left: &[StartingOption]) -> usize
```

- **`Phase::Applying` always has one set out:** it holds the option id and value being set, and `Purpose::Starting` is its request. With no value left to send the session goes straight to `Ready`, so "applying with nothing out" can't be represented.
- `ready` gains how the conversation was opened (`Opened::New`, `Opened::Continued`): a new one with values left applies them (`Step::apply_starting`), else the values are emptied and the agent is ready.
- `Step::apply_starting` loops: take `next_starting`'s value, `resolve` it against the held options; a miss adds its notice and loops; a match naming the current value loops; else it sends the set with the held key (`rpc.starting`, `Request::SetOption`), enters `Applying` and marks `Moment::BeforeRequest`. With none left: `Ready`.
- **The answer** (`Purpose::Starting`): read as `option_set` reads a client's (the list, or the value for an empty answer, or the agent's error as its notice), then `apply_starting` goes on.
- **The phase in every match:** `Applying` reads the agent's lines, isn't ended, is `NotReady` for prompts, sets, cancels and lists (`agents-session-list` lists while ready or choosing only), compares modes with the held options (`Compare::Held`), and for every stop (`end`, `refuse`, `fail`) behaves as `Ready` does: the lists are cleared and the set out is forgotten with the process's other requests (`rpc.close`).
- **Output lost while applying** (`Input::OutputLost`): the set's answer is gone, so it is forgotten, the notice "the agent didn't change NAME to SHOWN: its answer was lost while the terminal server restarted" is added, and the next value is tried.
- **Text from the config** in a notice is cleaned (`clean`) and bounded as every notice is (`bound`).

### 13. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **The checkpoint (format 2, amended):** `starting` is a state field written whole in every record and left out when empty: at most 32 values of at most 2 KiB, and empty from a conversation's first ready on, so it costs nothing after the start (`agents-checkpoint-deltas` decision 4: small and bounded). The phase `applying` carries `session`, the greeting's fields, `option` and `value`; `Purpose::Starting` is checkpointed as `starting`, unlike a client's set, because a phase waits on it.
- **A core restart** while applying adopts the phase and the set out, so the agent's answer is read as if nothing happened; if the holder's tail was cut, `OutputLost` does decision 12's. Before `session/new` answers, the values wait in `starting` as the rest of the start does.
- **A Brindle crash or quit** changes nothing on the server: the values are the session's. A first prompt not yet sent is dropped as today ("A launch's first prompt").
- **An upgrade** reads format 2: a state from before this change has no `starting` and no `applying` phase, so it reads as a session without values. A state with `applying` read by a development core from before this change is unreadable (its phase is unknown), as any unreleased amendment of format 2 is; no release has it.

### 14. Tests

- **Unit:** `starting.rs`'s `resolve` over every captured agent's options (category, id and name keys; value, name and case matches; Copilot's URL modes; Claude's `fast` select by `true`; a toggle by `on`; misses of each kind) and `next_starting`; the reducer: the start applies values in order before `Ready`, model first, matching after the previous answer; a miss and the agent's error each a notice; a current value sends nothing; prompts and sets refused while applying; a login before `session/new` keeps the values; a continue spends them unapplied; output lost while applying; a stop while applying. The checkpoint's round trip of `starting` and `applying` and an adoption answered after it; `agent_spawn_refusal`'s bounds; the config's key, its errors and the terminal profile's finding; `agent_spawn_request` carrying the values.
- **Protocol:** the new fixture, round trip and fuzzing.
- **Real roles** (`remote-agent/tests/agents.rs`, the fake ACP agent): a spawn with values sets them before the agent is ready, and a prompt sent meanwhile is refused; a continue sends none.
- **E2E** (`tests/e2e/cases/agent_options.rs`): `agent-option-defaults` (a `-p` launch whose profile sets the model by name, the mode by category and a toggle, plus one option the agent doesn't have: the sets reach the agent in order before the prompt, the dump shows the values and the notice, and the prompt is answered) and `agent-option-defaults-refused` (a value the agent doesn't offer and a set the agent refuses: both notices, and the prompt still goes).

## Risks / Trade-offs

- [A key matches a different option than meant, by name] → categories and ids win over names, and the notice names what wasn't found; the dump's `--- option` lines show what each agent calls its options.
- [A slow agent delays the first prompt by one round trip per value] → only values that differ are sent; captured agents answer at once.
- [A hung agent never becomes ready] → as with a hung `session/new`; the zone says it is starting and can be closed.
- [An agent resets an option after another was set] → model first; each value matches against the list as the last answer left it.
- [A continued conversation might lose its values in some agent] → capture request 1; applying to continues is then a small follow-up.
- [Starting modes add a `Mode:` notice to every new conversation] → it is the record of what the agent may do, as decision 5 of `agents-commands` wants.

## Migration Plan

Nothing to migrate: the key is new, the wire field is optional, and a checkpoint without `starting` reads as a session with none. Rollback is removing the key from the config.

## Capture requests

Not needed to build this change; each settles a flagged decision. No real agent is run here.

1. **A continued conversation's values** (decision 6), for Claude (`claude-agent-acp`), Codex (`codex-acp`) and Copilot: start a conversation, set the model to a non-default listed value and the mode to `plan` (`session/set_config_option`), send one prompt, end the agent, start it again and `session/resume` (and, separately, `session/load`) the same conversation; capture the answer's `configOptions` and `modes`. Wanted: whether the model and mode come back as set or as the agent's defaults.
