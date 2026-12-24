# Proposal

**Depends on:** `agents-antigravity-steps`, archived: it draws `update_steps` as a plan, so a plan that is asked for is also shown.
**Next:** `agents-composed-instructions`, which has everything this change leaves out.

**Status: approved by the user, 2026-12-24**, narrowed to what the live check showed to help.

## Why

Brindle draws an agent's plan as a list above the prompt, but only when the agent uses its plan tool. Antigravity often doesn't: asked to build a small website in steps, it kept no plan. Told in two lines that it runs in Brindle and should use the tool, it kept one, current to the end.

## What Changes

**Brindle adds two lines to the agent's own instructions when a conversation starts**, for an agent that takes added text the way Antigravity does:

> You are running in Brindle, a GUI client.
> - Track multi-step work with your plan tool (`update_steps`). Keep it current.

- **Only an agent that advertises it gets them**, never one known by its name alone. That is Antigravity from 1.5.16 on. Claude, Codex, Copilot, and every other agent get nothing.
- **They are added, never put in place** of the agent's own instructions.
- **An agent that refuses them** starts or loads the conversation without them, after one more request.
- **A person can find out what is sent:** the README has the text, and the terminal server's `core.log` has a line each time.
- No setting and no interface now.

## The live check

Run on 2026-12-24 with real agents, one run for each cell (Codex's runs without the text were done again, since the capture client had spoiled the first ones). The text had a line about questions too. P1 is a vague request about a settings file, and P2 a small website in steps.

| Agent | P1, without → with | P2, without → with | Result |
| --- | --- | --- | --- |
| Claude (`claude-agent-acp` 0.119.2) | asked with its question tool → guessed | no plan → no plan | no gain |
| Codex (`codex-acp` 2.17.0) | guessed → asked with a form, and in prose too | wrote all four files → did nothing, saying it was read-only | a gain and a loss, no plan either way |
| Antigravity (`agy` 1.6.1) | asked with its question tool → the same | **no plan → four `update_steps`, current to the end** | the one clear change |

No agent asked or planned too much. One run a cell shows a direction, not a rate.

## Capabilities

### Modified Capabilities

- `agent-sessions`: what a start carries for such an agent, and what its refusal does.

## Impact

- `remote-agent/src/acp/`: the offer (`v1/decode.rs`), the request (`v1/encode.rs`), the text and when it goes (`reduce/instructions.rs`), and the checkpoint. A log line in `server/core/agents.rs`.
- No client protocol, config, or interface change.
