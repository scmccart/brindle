# Design

## Context

See proposal.md for why. Facts this design rests on, from main at 09a38877:

- **Starting values exist end to end** (`agents-option-defaults`). An agent profile's `options` (`Profile::options: BTreeMap<String, OptionSetting>`, `src/config.rs`, checked against `MAX_STARTING_OPTIONS` and `MAX_STARTING_TEXT`) become `SPAWN_AGENT`'s `options: Vec<StartingOption>` through `spawn::starting_options` (`src/agent/spawn.rs`), in the table's sorted order. The server matches each key by category, then id, then name (`acp/reduce/starting.rs`, `resolve`), sets them model first and then in the order given (`next_starting`), each against the options as the previous answer left them, before the agent is ready. A miss is the warning notice `the profile's starting option "KEY" isn't one the agent offers` (`Unmatched`'s `Display`). Continues spend them unset.
- **`brindle agent` is parsed in `src/main.rs`** (`parse_args_from`) into `AgentLaunch { profile, cwd, prompt, choose }`; `-c`/`-r` are `LaunchChoice`. The launch plan is `workspace::launch::{LaunchWith, LaunchPlan}::Agent { …, first, choose }`, and the profile is checked by `launch_profile` (pure, `src/main.rs`), whose `LaunchRefusal` is printed with status 2, whether the launch becomes the instance or hands its request to one (`instance::Answer::Usage`).
- **The hand-off** (`src/instance.rs`) is one unversioned JSON line (`process R4` exception in `docs/architecture/README.md`): fields only added, each omitted when unset, unknown ones ignored, and a `kind` the instance can't open refused by name. `-c`/`-r` set the kind `agent-choose` (`AGENT_CHOOSE_KIND`) so an older instance refuses rather than open a new conversation, and `refusal_text` turns that refusal into "the running Brindle is older and can't continue a conversation".

**Rebased (task 1.1) on main at ffcbc97e.** Everything named above is where this section says. What moved since 09a38877: `Agent::spawn` starts through `Agent::spawned`, which builds the request on the session's thread and begins the pending chips with `spawn::starting_options`; the window starts zones through `zone_view::Starts` with a `NewAgent::Spawn` value (`e2e-move-down`), so the launch's values ride on it; `instance::Request::asked` refused everything as one `String`. No client or core message number is needed or claimed (no wire change).

## Goals / Non-Goals

**Goals:** a script or a person gives one launch's starting values on the command line, in the same words as the profile's `options`, over the profile's; malformed values fail as usage errors before any window; an older running Brindle never opens the tab without them.

**Non-Goals:** values for a continued conversation (`-c`, `-r`: decision 4); shortcut flags (`--mode`, `--model`); remembering a launch's values (`agents-option-memory` records only choices made in a conversation); values for `brindle terminal`. No wire, reducer state, checkpoint or dump change.

**Assumes:** nothing of `agents-option-memory` or `agents-option-restore-fresh`; it lands first of the three. It defines the layering both others use (decision 5): `agents-option-memory` adds the remembered layer between the profile's and the launch's.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `LaunchOption` (a key and an `OptionSetting`), `parse_launch_option` (`KEY=VALUE` to a value, or the usage error), the shared entry check | pure (argument parsing) | `brindle`, `src/main.rs` (parsing), `src/config.rs` (`check_option_entry`, taken out of the profile's checks so both use one) |
| `AgentLaunch::options`, `-o` in `parse_args_from` and its usage errors | pure | `src/main.rs` |
| The merged count's refusal (`launch_profile`) | pure | `src/main.rs` |
| `AgentRequest::options`, the kind `agent-options`, `refusal_text` | pure (codec, no IO) | `src/instance.rs` |
| `LaunchWith::Agent`/`LaunchPlan::Agent` carrying the values | pure | `src/workspace/launch.rs` |
| `starting_options(profile, layers)`: the layers merged by key | pure | `src/agent/spawn.rs` |
| The miss notice's wording | pure | `brindle-remote-agent`, `acp/reduce/starting.rs` (`Unmatched`) |
| Opening the tab with the values | shell (entity) | `src/workspace.rs`'s launch path, as it passes `first` today |

No crate reference or closed dependency list changes (`ports R1`, `R3`); no platform code (`ports R4`).

## Decisions

Each was **decided by the implementer, flagged** for review (the user was away; see `~/.cache/claude-tasks/brindle/agents-options/decisions.md`). **UX** and **CONFIG** mark the calls the user sees.

### 1. The flag: `-o/--option KEY=VALUE`, repeatable (Q1; **UX**, flagged)

- KEY is what a profile's `options` key is: a category word (`mode`, `model`, `model_config`, `thought_level`), an option id, or an option name, matched by the server as for the profile (`agents-option-defaults` decisions 1 and 2). So `-o mode=plan`, `-o model=sonnet`, `-o effort=high`, `-o "Fast mode=true"`.
- The value is split at the first `=`, so a value may hold `=`.
- *Why generic:* every option the profile can name, one rule, nothing to add when agents add options. *Alternative:* `--mode` and `--model` alone: shorter for the two common cases but can't reach thinking level or Claude's `fast`, and a third flag per category later. Shortcuts stay possible as an additive change that expands to `-o`.
- `-o` is free under `agent` (`-o` means nothing anywhere in Brindle's arguments today).

### 2. On/off values: `true` and `false` (**UX**, flagged)

- VALUE exactly `true` or `false` is `OptionSetting::Flag`, anything else `OptionSetting::Text`, so `-o fast=true` reaches Claude's `fast` select of `off`/`on` the way the profile's `fast = true` does (`agents-option-defaults` decision 2). The text `on`/`off` still matches a toggle or a select valued `on`/`off` on the server.
- *Alternative:* everything text: `fast=true` would then miss Claude's select, a trap the profile's TOML doesn't have.

### 3. Usage errors (Q3)

`parse_launch_option` (pure) refuses, each as a usage error (status 2, nothing opened) naming `-o`/`--option`:

| Input | Text |
| --- | --- |
| no `=` | `-o takes KEY=VALUE, as -o mode=plan` |
| empty KEY or VALUE | `-o: the key is empty` / `-o: mode has no value` |
| KEY or VALUE over 1 KiB, or holding a control character | the profile check's own words (`check_option_entry`), so both say it the same way |
| a KEY given twice, ASCII case ignored | `-o mode was given twice` |
| a 33rd value | `brindle agent takes at most 32 -o values` |
| `-o` under `terminal`, or before any subcommand | `-o belongs to brindle agent: brindle agent [PROFILE] -o KEY=VALUE` |
| `-o` with `-c` or `-r` | decision 4's |

The bounds are the protocol's (`MAX_STARTING_OPTIONS`, `MAX_STARTING_TEXT`), as the profile's are (`agents-option-defaults` decision 10), so what the command line takes the server takes. The entry check (empty key, length, control characters) moves from the profile's checks into `config::check_option_entry`, and both callers use it (`types R6`: one parse at the boundary).

### 4. Not with `-c` or `-r` (**UX**, flagged)

- `brindle agent -c -o model=opus` is a usage error: `-o sets a new conversation's starting values; a continued conversation keeps its own (-c)`.
- *Why:* starting values are for new conversations (`agents-option-defaults` decision 6), and a continued one gets its own values back (`agents-option-restore`, and `agents-option-restore-fresh` for a new session). Accepting `-o` there would either be ignored (a silent surprise) or need a third kind of value, set over the conversation's own, with its own order against the restore. `-r` could end in New conversation, where the values would apply, but a launch whose `-o` applies only on one of the list's buttons is hard to explain.
- *Later:* setting a value over a continued conversation is an additive change that loosens this error.

### 5. Layers and the merged bound (Q1, Q3)

- `spawn::starting_options` takes the profile and the layers above it and gives `SPAWN_AGENT`'s list: the profile's entries in table order, minus each whose key a later layer names (ASCII case ignored), then each later layer's in its own order. This change has one later layer, the launch's (`-o` order); `agents-option-memory` puts the remembered one between them.
- Two different keys can reach one option (`model` and `Model` are one key; `thought_level` and `effort` are two). The server sets in the order given, model first (`next_starting`), so the later layer's value is set later and wins; nothing new is needed on the server.
- **The merged bound:** the profile's 32 and the launch's 32 can together exceed `MAX_STARTING_OPTIONS`. `launch_profile` (pure, against the config of the Brindle that opens the tab) refuses that with `LaunchRefusal`, printed with status 2, as an unknown profile is: `a conversation takes at most 32 starting values; Claude's options and the -o values name 35`. The server's own refusal past 32 (`agent_spawn_refusal`) stays as the last guard and is never reached from Brindle.

### 6. The hand-off (Q2)

- `AgentRequest` gains `options: Vec<LaunchOption>` (omitted when empty), each `{ "option": KEY, "value": { "kind": "text", "text": … } | { "kind": "flag", "on": … } }`, the same JSON form as `SPAWN_AGENT`'s `StartingOption`, written by instance.rs's own serde types (the instance line isn't the client protocol and shouldn't change with it).
- A request with options has the kind `agent-options` (`AGENT_OPTIONS_KIND`). This version reads it as an agent request (as it reads `agent-choose`); a Brindle from `agents-launch-commands` on refuses the unknown kind by name, and `refusal_text` turns that into `the running Brindle is older and can't take --option values (…)`, status 1, as for a continue. Since `-o` and `-c`/`-r` never meet (decision 4), the two kinds never need combining.
- A Brindle from before `agents-launch-commands` ignores `kind` and raises its window without a tab, as it already does for any `brindle agent` launch (`command-line`'s "The hand-off across versions").
- The instance checks the values again when it reads them (`parse_launch_option`'s check, `railway R10`), answering `usage:` for a bad one, so another program writing the socket can't pass what the command line refuses.
- **Versions that meet** (`process R4` exception): this version's launch and instance; an older instance (refuses by kind); an older launch (sends no `options`, reads as before). Pinned by instance.rs's transcript tests: a request with options encodes to a fixed line, an older instance's refusal maps to decision 6's text, and the line with options decodes to `Forward::Agent` with them.

### 7. Whose values they are (**UX**, flagged)

- The launch's values go into `LaunchPlan::Agent` and the zone's first `SPAWN_AGENT`, and nowhere else: not the session state, not the zone after its first spawn. A stopped zone's New conversation, a split, and a restored tab start with the profile's values (and the remembered ones, once `agents-option-memory` lands).
- *Why:* a flag is one run's; carrying it into later conversations would make a zone behave unlike its profile with nothing on screen saying why. A choosing start (only through `-r`, refused with `-o`) never meets them.
- The pending option chips show the merged values while the agent starts (`agent-zones`' "Pending starting options"), so the launch's value is what the zone shows pending.

### 8. The miss notice names no profile

`Unmatched`'s text becomes `the starting option "KEY" isn't one the agent offers` and `the starting value "VALUE" for NAME isn't one the agent offers` (dropping "the profile's"), since a value may now come from the command line. The server can't tell the layers apart and needn't: the key in the notice is what the person wrote. The specs already say "the starting option `speed` isn't one the agent offers"; only fixtures and tests that match the text change.

### 9. Types and failures (`types R1`, `R6`; `railway R1`, `R10`)

- `LaunchOption { option: String, value: OptionSetting }` holds only checked entries: `parse_launch_option` is its one constructor from text, and `AgentLaunch::options: Vec<LaunchOption>` can't hold a duplicate key (checked as each is added).
- Every failure is a usage error before any window (status 2), or the instance's `usage:`/refusal answer (status 2 or 1); none reaches a tab. A value the agent doesn't offer is the server's notice in the conversation (decision 8), as for the profile's.

### 10. Design system

The change adds no part. What a person sees is existing parts with a value from a new source.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The pending option chips under the prompt input, showing a launch's values | as built for `agents-option-defaults` ("Pending starting options") in `brindle-ui` | none: the values come from the merged list | none |
| The notice in the conversation for a value the agent doesn't offer | AI Elements' Chat marker (`Marker::icon`, approved gap G4 in `ui/README.md`), https://ui.shadcn.com/docs/ai-elements | its words drop "the profile's" | none |
| Usage text on standard error | not a GUI part | | none |

No gap to approve.

## Chosen in implementation

Small choices the design left open, made while applying it:

- **Where `LaunchOption` lives:** at the crate root (`src/main.rs`), beside `AgentLaunch`, with `LaunchOption::new(key, value)` as its checked constructor (empty key, empty text value, then `config::check_option_entry`) and `parse_launch_option` splitting the text and calling it, so the instance's second check (decision 6) is the same code. `AgentLaunch::options` is private, filled through `AgentLaunch::add_option` (the duplicate and the 33rd value).
- **The shared check's shape:** `config::check_option_entry(key, &OptionSetting) -> Option<OptionEntryProblem>`, the problem's `words()` shared: the profile's text stays `options has a key or value over 1 KiB`, and `-o`'s is `-o has a key or value over 1 KiB`.
- **`usage:` for a bad value handed over:** `Request::asked` now fails with `instance::Unasked::{Refused, Usage}`. A bad `-o` value, a duplicate, a 33rd value, and options with `choose` (which only another program could write) are `Usage` (status 2); an unknown kind, missing agent fields, and a bad prompt stay `Refused` (status 1) as before.
- **The merged bound's one check:** `agent_profile` in `src/main.rs`, used by `launch_profile` and `forwarded_launch`, refusing with `LaunchRefusal::TooManyOptions { profile, named }`, `named` being the merged list's length (a key both layers name counts once).
- **The spawn path:** `Agent::spawn` takes the launch's values, and `Agent::spawned` computes `starting_options(profile, launch)` once for both the request and the pending chips; `agent_spawn_request` still sends the profile's alone, which a zone's own new sessions (`renew`, restart) use, so nothing there can carry the launch's.
- **Flag spelling in messages:** the usage texts say `-o` as decision 3's table does, except `… belongs to brindle agent`, which names the flag as typed (`--option`), as `-c`/`-r`'s does.
- **Fixtures:** the remote protocol's `client-agent-starting-options` transcript keeps its sample notice text: it pins bytes, and its text is an arbitrary value, not the reducer's.

## Risks / Trade-offs

- [A key reaches a different option than meant] → as for the profile's keys; the notice names a miss, and the dump's `--- option` lines show what the agent calls its options.
- [A script passes `-o` with `-c` and expects it to apply] → a usage error says why, rather than a silent ignore.
- [An older running Brindle] → refused with status 1 and a reason; the user restarts Brindle or drops `-o`.
- [Two spellings of one option in the profile and on the command line] → the launch's is set later and wins.

## Migration Plan

Nothing to migrate: the flag, the request field and the kind are new. A request without `options` is byte for byte what it was. Rollback is reverting; an older launch never sends the kind.

## Open Questions

None that changes the specs or the tasks.
