## ADDED Requirements

### Requirement: Starting values on the command line
Under `agent`, Brindle SHALL accept `-o/--option KEY=VALUE`, any number of times and in any order with PROFILE, `-d` and `-p`: a starting value for the new conversation the launch opens, KEY named as a profile's `options` key. VALUE `true` or `false` SHALL be an on/off value, any other a text. A launch's value SHALL replace the profile's for the same key, ignoring ASCII case, and SHALL be set after the profile's others.

#### Scenario: A one-off model
- **WHEN** profile `Claude` sets `options = { mode = "plan", model = "sonnet" }`, and the user runs `brindle agent Claude -o model=opus -p 'review this'`
- **THEN** an active agent tab of `Claude` opens whose agent session is started with the starting values `mode` `plan` and `model` `opus`, and `review this` is sent once they are set

#### Scenario: An on/off value
- **WHEN** the user runs `brindle agent Claude -o fast=true`
- **THEN** the agent session is started with the on value for `fast`, as the profile's `fast = true` would give

#### Scenario: Keys compared without case
- **WHEN** profile `Claude` sets `options = { model = "sonnet" }`, and the user runs `brindle agent Claude -o Model=haiku`
- **THEN** the agent session is started with the one starting value `Model` `haiku`

### Requirement: Command-line starting values that can't be used
These SHALL print usage naming the option and exit with status 2, opening no window: a value with no `=`; an empty KEY or VALUE; a KEY or VALUE over 1 KiB or holding a control character; a KEY given twice, ignoring ASCII case; over 32 values; `-o` under `terminal`, with no subcommand, or with `-c` or `-r`.

#### Scenario: No equals sign
- **WHEN** the user runs `brindle agent Claude -o plan`
- **THEN** Brindle prints usage naming `-o` and saying a value is KEY=VALUE, and exits with status 2 without opening a window

#### Scenario: With a continue
- **WHEN** the user runs `brindle agent Claude -c -o model=opus`
- **THEN** Brindle prints usage naming `-o` and saying a continued conversation keeps its own values, and exits with status 2 without opening a window

#### Scenario: Under the terminal subcommand
- **WHEN** the user runs `brindle terminal Work -o mode=plan`
- **THEN** Brindle prints usage saying `-o` belongs to `brindle agent`, and exits with status 2 without opening a window

### Requirement: Too many starting values with the profile's
A launch whose `-o` values and its profile's `options` together name more than 32 keys SHALL be refused by the Brindle that would open the tab, against its own config, as an unknown profile is: with status 2 and nothing opened.

#### Scenario: Too many with the profile's
- **WHEN** profile `Claude` sets 30 starting options, and the user runs `brindle agent Claude` with three `-o` values naming other keys
- **THEN** the launch prints that a conversation takes at most 32 starting values, and exits with status 2 without opening a tab

### Requirement: A launch's starting values handed to a running Brindle
A `brindle agent` launch with `-o` handed to a running Brindle SHALL carry its values, which that Brindle SHALL use for the tab it opens. A running Brindle from before `-o` SHALL NOT open a tab without them: the launch SHALL print that the running Brindle is older and can't take `--option` values, and exit with status 1.

#### Scenario: Handed to this version
- **WHEN** Brindle runs, and the user runs `brindle agent Claude -o mode=plan` in a shell
- **THEN** the `brindle` command exits, and Brindle's window gains an active agent tab of `Claude` started with the starting value `mode` `plan`

#### Scenario: Handed to an older Brindle
- **WHEN** a Brindle from before this change runs, and the user runs `brindle agent Claude -o mode=plan` with this version
- **THEN** no tab opens, the launch prints that the running Brindle is older and can't take `--option` values, and exits with status 1
