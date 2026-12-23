# Spec Delta

## ADDED Requirements

### Requirement: A message sent now in the dump
In an agent zone's dump, a `--- send-now how=steer|stop` line SHALL follow the `--- queued waiting` line while its `Send now` button shows, saying what it does. A message on its way SHALL read `--- queued sending how=steering|stopping remove=no|remove|discard "TEXT"`, `remove` naming its row's button, and a held one the agent may have `reason=unconfirmed`. A user message a running turn took SHALL add ` steered=yes` to its entry line. `--wait-for` SHALL match these lines.

#### Scenario: Offered
- **WHEN** an agent without steering works, `next` is queued, and the dump is taken
- **THEN** the dump has `--- queued waiting "next"` followed by `--- send-now how=stop`

#### Scenario: With the agent
- **WHEN** `next` was given to the running turn, the agent hasn't answered, and the dump is taken
- **THEN** the dump has `--- queued sending how=steering remove=no "next"` and no `--- send-now` line

#### Scenario: Taken by the turn
- **WHEN** the running turn took `next` as entry 3, and the dump is taken
- **THEN** the dump has `--- entry 3 user steered=yes "next"` and no `--- queued` line

## MODIFIED Requirements

### Requirement: Driving an agent zone
`--send` SHALL type into the agent zone's prompt input, as into any focused text input. `--key` SHALL press keys there (enter sends, shift-enter adds a line, escape stops a turn, tab fills in ghost text, else moves among the zone's stops), and `--action` SHALL run the agent actions. The `--- focus` line SHALL report `agent stop=NAME`, NAME being `prompt`, `queued:send-now`, `queued:remove`, `queued:send-again`, `queued:discard`, `permission:<entry>:<option>` or `stop`.

#### Scenario: Focus on an option
- **WHEN** permission request entry 3 with options `allow-once` and `reject-once` is pending, nothing is queued, the prompt input has focus, and Brindle runs `--key tab --dump-screen-after 2`
- **THEN** the dump's focus line reads `--- focus agent stop=permission:3:reject-once modality=keyboard`

#### Scenario: Answer from the keyboard
- **WHEN** the same request is pending and Brindle runs `--key tab --key enter --dump-screen-after 2`
- **THEN** the dump's permission entry says `reject-once` was chosen

#### Scenario: Allow from the keyboard
- **WHEN** the same request is pending and Brindle runs `--key tab --key tab --key enter --dump-screen-after 2`
- **THEN** the dump's permission entry says `allow-once` was chosen

#### Scenario: Send a held prompt from the keyboard
- **WHEN** `next` is held, no turn runs, the prompt input has focus, and Brindle runs `--key tab --key enter --dump-screen-after 2`
- **THEN** the dump has no `--- queued` line and an entry `user "next"`

#### Scenario: Focus on Send now
- **WHEN** a turn runs, `next` is queued with `Send now` offered, the prompt input has focus, and Brindle runs `--key tab --dump-screen-after 2`
- **THEN** the dump's focus line reads `--- focus agent stop=queued:send-now modality=keyboard`

### Requirement: The predicted prompt in the dump
In an agent zone's dump, a `--- suggestion "TEXT"` line SHALL follow the `--- prompt` line while the prompt input has the predicted prompt to show as ghost text, also while a draft hides it, TEXT the whole prediction.

#### Scenario: A prediction shown
- **WHEN** no turn runs, the agent predicted `Run the tests`, and the dump is taken
- **THEN** the dump has `--- suggestion "Run the tests"`

#### Scenario: No button while a turn runs
- **WHEN** the session holds a prediction, a turn is working, and the dump is taken
- **THEN** the dump has no `--- suggestion` line

### Requirement: Agent zone control names
An agent zone's controls SHALL be named by the words its focus stops print on the dump's focus line, such as `prompt`, `stop`, `continue`, `queued:send-now`, `queued:remove`, `login:ID`, `permission:N:OPTION`, `failure:N:ACTION`, `sheet:close` and `attachment:N:I`, and its scroll-to-bottom button, Earlier row, and prompt input's `+`, submit and option buttons `scroll-to-bottom`, `earlier`, `prompt-add`, `submit` and `option:ID` (ID as the `--- option` lines print it).

#### Scenario: Answering a permission by a press
- **WHEN** an agent zone shows a pending permission at entry 3 with an option `allow-once`, and Brindle runs with `--click @permission:3:allow-once --dump-screen-after 3`
- **THEN** the dump's entry line for 3 reads `outcome=selected:allow-once`

#### Scenario: A press on the stop button
- **WHEN** an agent zone's turn is working, and Brindle runs with `--click @stop`
- **THEN** the turn ends as cancelled, as it does on escape

#### Scenario: A message's copy button
- **WHEN** an agent zone shows agent message 2, and Brindle runs with `--click @copy-message:2 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds message 2's Markdown source

#### Scenario: Sending a queued message now by a press
- **WHEN** an agent zone's turn runs with `next` queued and `Send now` offered, and Brindle runs with `--click @queued:send-now`
- **THEN** `next` is sent as a press of `Send now` sends it
