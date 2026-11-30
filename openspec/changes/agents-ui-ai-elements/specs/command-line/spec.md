## MODIFIED Requirements

### Requirement: Usage in the dump
In an agent zone's dump, while its conversation has a usage or a cost, the dump SHALL print `--- usage[ used=N size=N percent=P|none][ cost=AMOUNT currency="C"] level=normal|high label="TEXT"` after the `--- option` lines and before the first `--- entry` line: the tokens used and the window's size, the share (`none` for a size of 0), the cost as the agent sent it, whether it is nearly full, and the context usage button's text. `--wait-for` SHALL match it.

#### Scenario: Usage in the dump
- **WHEN** the fake ACP agent reports 29754 tokens of 400000, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 level=normal label="7% context"`

#### Scenario: Waiting for a full window
- **WHEN** Brindle runs `--wait-for 'level=high'` against a fake ACP agent that later reports 340000 tokens of 400000
- **THEN** the later steps run once the usage is marked nearly full

#### Scenario: No usage
- **WHEN** the agent has sent no usage, and the dump is taken
- **THEN** the dump has no `--- usage` line

### Requirement: The session's details in the dump
While an agent zone's conversation holds anything else its agent said of the session, the dump SHALL print `--- session-info[ updated="TIME"][ info=JSON][ usage=JSON][ omitted=N]` right after the `--- usage` line's place: the time the agent last said the conversation changed, every other key of its `session_info_update`s and of its `usage_update`s as compact JSON with each object's keys in order, and how many keys were left out. `--wait-for` SHALL match it.

#### Scenario: A cost and the session's details
- **WHEN** the fake ACP agent reports 29754 tokens of 400000 at 0.25 USD with `_meta` `{"_claude/model": "m"}`, then a `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 cost=0.25 currency="USD" level=normal label="7% context · $0.25"` followed by `--- session-info updated="2026-11-28T19:05:19.463Z" usage={"_meta":{"_claude/model":"m"}}`
