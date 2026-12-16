# Proposal

## Why

`real_core::a_first_prompt_to_an_agent_needing_a_login_is_left_as_the_draft` failed on PR #280's Windows build: the draft was empty. The launch's `-p` prompt ends one of two ways when the agent needs a login with no method Brindle can run, depending on an order the zone doesn't control:

- The login demand comes before the session runs: the zone never hands the prompt over and makes it the draft (`settle_early`'s rule for a login it can't run, issue #215).
- The session runs first, while the agent starts: the zone hands the prompt over, the server queues it (`agents-fast-start`, decisions 1 and 2) and keeps it through the login demand. The zone has nothing left to settle, and the prompt stays queued for good, though it can never go: the login is done elsewhere, then the profile opened again.

The spec's scenario "Login demanded" described the second outcome, the code and its test the first. On 2026-12-15 the user decided it is always the draft.

## What Changes

- A launch's prompt the server took is remembered (`Early::Queued`) until the agent is past starting and logging in.
- When the agent then needs a login the zone can't run while the server holds that prompt as waiting, the zone sends `AGENT_UNQUEUE` and makes the prompt the draft (`First::Unqueue`).
- The spec's "Login demanded" scenario says the draft, with no queue row, and a scenario covers the prompt queued before the demand.

## Impact

- `agent-zones`, "A launch's first prompt".
- `src/agent/model/{prompt,ledger}.rs`, `src/agent/mod.rs`. The server is unchanged.
