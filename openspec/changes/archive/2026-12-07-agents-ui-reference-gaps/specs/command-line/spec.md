# Spec Delta

## ADDED Requirements

### Requirement: Relayed text in the dump
In an agent zone's dump, user-side text the agent sent during a live turn SHALL have its own entry kind, `--- entry N relayed[ after=M] open=yes|no "TEXT"`, `M` the entry it is nested under when there is one, `open=yes` while the zone's sheet shows it, and TEXT the whole text on one line. `--wait-for` SHALL match it.

#### Scenario: After a tool call
- **WHEN** the fake ACP agent reports tool call 3 and then sends the user-side text `continue` in the same turn, and the dump is taken
- **THEN** the dump has `--- entry 4 relayed after=3 open=no "continue"`, and no `--- entry 4 user` line

#### Scenario: A relayed text's sheet
- **WHEN** the user has pressed that relayed text's line, and the dump is taken
- **THEN** the dump has `--- entry 4 relayed after=3 open=yes "continue"`

### Requirement: Citations in the dump
Each citation in a rendered block SHALL add, after that block's line and its link lines, a `--- citation entry=N part=K target="URI" text="LABEL"[ title="…"][ description="…"] action=ACTION` line, ACTION as a link's. `--wait-for` SHALL match it.

#### Scenario: A web source
- **WHEN** entry 2 ends its paragraph with a resource link to `https://docs.rs/gpui` titled `gpui`, and the dump is taken
- **THEN** the dump has, after that paragraph's block line, `--- citation entry=2 part=0 target="https://docs.rs/gpui" text="docs.rs" title="gpui" action=open`

## MODIFIED Requirements

### Requirement: Debug hooks in an agent zone
When the active zone is an agent zone, `--dump-screen-after` SHALL print, in place of the terminal's lines, a `--- agent` line (zone, state, name, turn, activity, status), a `--- entry` line per entry the zone holds, in order (id, kind, fields, text on one line), a `--- working` line while the working row shows (its text), a `--- queued` line while the slot holds a prompt (waiting, or held and why), a `--- conversation` line (the count of entries the zone holds, at the end or away, the earlier entries not yet loaded as a count, `loading` or `none`, and a failed fetch's reason) and a `--- prompt` line (status, refusal). A permission's `--- entry` line SHALL list its options in the agent's order. `--wait-for` SHALL match those lines.

#### Scenario: A turn in the dump
- **WHEN** Brindle runs `brindle agent Fake -p hi --wait-for 'Hello!' --dump-screen-after 2` against a fake ACP agent that answers `Hello!`
- **THEN** the dump has `--- entry 1 user "hi"` and `--- entry 2 agent "Hello!"`, a `--- agent` line with `turn=ended:end_turn activity=done`, and no `--- working` line

#### Scenario: A pending permission in the dump
- **WHEN** the fake ACP agent asks permission with options `allow-once` and `reject-once`, and the dump is taken
- **THEN** the permission's `--- entry` line names both options and says it is pending

#### Scenario: A held prompt in the dump
- **WHEN** `next` was queued, the user stopped the turn, and the dump is taken
- **THEN** the dump has `--- queued held reason=cancelled "next"`

#### Scenario: Working in the dump
- **WHEN** the fake ACP agent has the prompt `hi`, reports tool call `Read main.rs` as in progress and waits, and the dump is taken
- **THEN** the dump has `--- working "Working…"` after the entry lines

#### Scenario: Earlier entries in the dump
- **WHEN** an agent zone shows the newest page of a conversation with 300 entries before it, and the dump is taken
- **THEN** the dump has `--- entry` lines only for the entries the zone holds, and its `--- conversation` line has `earlier=300`

#### Scenario: A short conversation in the dump
- **WHEN** the dump is taken of an agent zone whose whole log fits in one page, at its end
- **THEN** its `--- conversation` line reads `entries=N at=end earlier=none`, so waits and checks on `conversation entries=N` and `entries=N at=end` still match

#### Scenario: Waiting for earlier entries
- **WHEN** Brindle scrolls an agent zone to its top with `--key shift-pageup` steps, then runs `--wait-for 'earlier=none'`
- **THEN** the later steps run once the zone holds the session's whole log

### Requirement: Tool call rows in the dump
In an agent zone's dump, a tool call's `--- entry` line SHALL say, after its status and before its title, whether its detail shows (`open=yes` while the zone's sheet shows it, `open=no`, `open=permission` while a pending permission request shows its detail, or `open=none` when it has nothing to open) and how many content items it holds (`items=N`).

#### Scenario: A running tool call
- **WHEN** the fake ACP agent reports a tool call with one diff as in progress, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

#### Scenario: A running tool call with rows open while they run
- **WHEN** the fake ACP agent reports a tool call with one diff as in progress, Brindle runs `--action agent_previous_tool_call` to open its sheet, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=yes items=1`

#### Scenario: A finished tool call
- **WHEN** the fake ACP agent then reports that tool call as completed, with no sheet open, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

### Requirement: Commands and options in the dump
In an agent zone's dump, after the `--- agent` line, the dump SHALL print a `--- commands count=N` line when the session has commands, and one `--- option` line per session option in the order the zone shows them (its id, category, kind, current value, name, and the number of choices for an option with choices, then, when the agent says which choice stands for its default and what it resolves to, `default="CHOICE" resolves="VALUE"`). `--wait-for` SHALL match these lines.

#### Scenario: Options in the dump
- **WHEN** the fake ACP agent offers a mode option with five choices and `auto` current, and the dump is taken
- **THEN** the dump has `--- option id="mode" category=mode kind=select current="auto" name="Mode" choices=5`

#### Scenario: A toggle in the dump
- **WHEN** the fake ACP agent offers an on/off option `Fast mode` of category `speed` that is off
- **THEN** the dump has `--- option id="fast" category=other:speed kind=toggle current=off name="Fast mode"`

#### Scenario: A default that resolves
- **WHEN** the effort option's `default` choice is current and the agent says it resolves to `high`, and the dump is taken
- **THEN** the option's line ends `choices=4 default="default" resolves="high"`

#### Scenario: Waiting for a change
- **WHEN** Brindle runs `--action agent_next_mode --wait-for 'current="plan"'` against a fake ACP agent that confirms the mode `plan`
- **THEN** the later steps run once the option has changed
