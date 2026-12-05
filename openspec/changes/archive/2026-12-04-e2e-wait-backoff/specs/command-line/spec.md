## ADDED Requirements

### Requirement: Waiting for a line of the dump
Brindle SHALL support a repeatable `--wait-for-dump <TEXT>` step, which holds the steps after it until the dump `--dump-screen-after` would print at that moment, without its wait lines, contains TEXT, unescaped as for `--send`. It SHALL otherwise behave as `--wait-for` does: the same limit, warning and timeout. The dump SHALL print `--- wait-for-dump timeout "TEXT"` for each that timed out and `--- wait-for-dump pending "TEXT"` for each still waiting.

#### Scenario: Waiting for the palette
- **WHEN** Brindle runs with `--action open_command_palette --wait-for-dump '--- focus palette' --send 'split' --dump-screen-after 6`
- **THEN** the dump's input line holds `split`, and nothing was typed into the terminal

#### Scenario: A line that never shows
- **WHEN** Brindle runs with `--step-interval 0.1 --wait-for-dump 'NEVER' --dump-screen-after 6`
- **THEN** the dump contains the line `--- wait-for-dump timeout "NEVER"` and no `--- wait-for timeout` line

### Requirement: A run dumps as soon as its texts show
`--dump-when <TEXT>`, repeatable, SHALL make `--dump-screen-after <SECONDS>` the latest time for the dump rather than its time. Once the last step has run, Brindle SHALL print the dump and quit as soon as it contains every `--dump-when` TEXT, unescaped as for `--send`, and the dump printed SHALL be the one that matched. A run without `--dump-when` SHALL dump as "Debug automation hooks" says.

#### Scenario: Dumped when ready
- **WHEN** Brindle runs with `--send 'echo ready-$((1+1))\r' --dump-when 'ready-2' --dump-screen-after 20`
- **THEN** the dump shows `ready-2` and has no `--- dump-when` line, and Brindle has exited before 20 seconds have passed

#### Scenario: Not before the last step
- **WHEN** Brindle runs with `--action open_command_palette --key escape --dump-when '--- focus terminal' --dump-screen-after 10`
- **THEN** the dump shows no palette and focus on the terminal: it was taken after escape closed the palette, although focus was on the terminal before the first step too

#### Scenario: Every text must show
- **WHEN** Brindle runs with `--send 'echo a-$((1+1))\r' --send 'echo b-$((2+2))\r' --dump-when 'a-2' --dump-when 'b-4' --dump-screen-after 20`
- **THEN** the dump shows both `a-2` and `b-4`

### Requirement: A dump text that doesn't show by the deadline
When the deadline comes before every `--dump-when` TEXT has shown after the last step, Brindle SHALL print the dump then, as it would without `--dump-when`, followed by one `--- dump-when timeout "TEXT"` line (TEXT escaped onto one line) for each TEXT the dump doesn't contain, after the wait lines.

#### Scenario: A text that never shows
- **WHEN** Brindle runs with `--dump-when 'NEVER' --dump-screen-after 3`
- **THEN** the dump is printed about 3 seconds after the window opens, and its last line is `--- dump-when timeout "NEVER"`

#### Scenario: Steps still running at the deadline
- **WHEN** Brindle runs with `--wait-for 'NEVER' --dump-when 'NEVER' --dump-screen-after 3`
- **THEN** the dump has the line `--- wait-for pending "NEVER"`, followed by `--- dump-when timeout "NEVER"`

### Requirement: Ready pacing
A run with `--dump-when` SHALL be ready-paced. A `--wait-for` or `--wait-for-dump` step SHALL start looking as soon as the step before it has run, or when the window opens if it is the first step, and the step after a wait SHALL run as soon as the wait ends, found or timed out. Every other step SHALL keep the step interval after the step before it, and a first step that isn't a wait the usual one and a half intervals.

#### Scenario: A step after a wait runs at once
- **WHEN** Brindle runs with `--step-interval 10 --wait-for-dump '--- screen ' --send 'echo fast-$((2+2))\r' --dump-when 'fast-4' --dump-screen-after 8`
- **THEN** the dump shows `fast-4`, although at the interval's spacing the `--send` would be due 25 seconds after the window opens

#### Scenario: Plain steps keep the interval
- **WHEN** Brindle runs with `--step-interval 10 --wait-for-dump '--- screen ' --send 'echo one-$((0+1))\r' --send 'echo two-$((1+1))\r' --dump-when 'one-1' --dump-screen-after 8`
- **THEN** the dump, taken at the deadline, shows `one-1` and not `two-2`, since the second `--send` is due 10 seconds after the first

### Requirement: A stale wait is logged
In a ready-paced run, Brindle SHALL log a warning naming each wait step, and each `--dump-when` TEXT, whose text already showed just before the last step before it that isn't a wait ran: such a wait can't tell that step's effect, and with no interval before the next step it would let that step run too early.

#### Scenario: A wait for what was already there
- **WHEN** Brindle runs with `--send 'echo mark-$((3+3))\r' --wait-for 'mark-6' --send 'true\r' --wait-for 'mark-6' --dump-when 'mark-6' --dump-screen-after 10`
- **THEN** its log has a warning naming the second `--wait-for` and one naming the `--dump-when`, and none for the first `--wait-for`

### Requirement: Ready-paced runs are checked before the run
`--dump-when` without `--dump-screen-after`, or with `--latency-bench`, SHALL be refused as a usage error naming `--dump-when`, before any window opens, as the other debug steps are.

#### Scenario: No deadline
- **WHEN** Brindle runs with `--dump-when ready` and no `--dump-screen-after`
- **THEN** it prints usage naming `--dump-when` and exits with status 2, without opening a window

#### Scenario: With the latency benchmark
- **WHEN** Brindle runs with `--latency-bench 10 --dump-when ready --dump-screen-after 5`
- **THEN** it prints usage naming `--dump-when` and exits with status 2, without opening a window
