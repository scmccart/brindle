# Proposal

**Depends on:** `agents-brindle-instructions`, which sends Antigravity two lines and has the one function (`compose` in `remote-agent/src/acp/reduce/instructions.rs`) where more parts join.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-24).** Split from `agents-brindle-instructions` when the user narrowed that to what the live check showed to help. The user expects this one: they will want system prompts composed, taking the agent and the settings into account. It has no design, specs, or tasks yet.

## Why

What helps an agent work well in Brindle differs by agent, and what a person wants to tell it differs by person. One fixed text fits neither. Today Antigravity alone gets a text, and nobody can turn it off, change it, or add to it.

## What Changes

**The text a conversation starts with is composed from the agent and the settings**, in this order, each part only when it applies:

| Part | From |
| --- | --- |
| "You are running in Brindle, a GUI client." | always, when another part follows |
| Use the plan tool, by its name | the agent, where a check showed a gain |
| Ask with the question tool, never in prose | the agent, where a check showed a gain |
| The person's own lines | the agent profile |

- **It is added, never put in place** of the agent's own instructions. `override` would drop its tool and safety instructions, so it isn't offered.
- **Files aren't mentioned:** the MCP server's own instructions cover them, for the sessions that have it.
- **A tool's name** is given only when a recording has it, since a wrong one is worse than none: `AskUserQuestion` for Claude, and `ask_question` and `update_steps` for Antigravity.

### The setting

- An agent profile's editor shows the text as it is sent, with a switch for Brindle's lines (its default is to decide), and a field for the person's own, which go after Brindle's.
- The switch turns off Brindle's lines alone. The person's own are sent as long as there are any.
- A change counts from the next conversation. A running one keeps what it started with.

### Which agents can take it

| Agent | How | Seen in |
| --- | --- | --- |
| Claude | ACP's `systemPrompt`, `append` | 0.112.0 to 0.119.2 advertise it, and 0.119.2 took it |
| Codex | ACP's `systemPrompt`, `append` | 2.12.0 to 2.17.0 advertise it, and 2.17.0 took it |
| Antigravity | its own `_meta.antigravity.systemPrompt`, `append` | built (`agents-brindle-instructions`) |
| Copilot | not possible | up to 1.0.129 advertises nothing |

An agent that takes no text gets nothing, and the profile's editor says so. The text is never put into the person's prompt instead.

## What the live check found

2026-12-24, one run for each cell, with both lines (questions and plans). P1 is a vague request about a settings file, and P2 a small website in steps.

- **Claude: no gain.** In P1 it asked with `AskUserQuestion` without the text, and guessed with it. In P2 it kept no plan either way.
- **Codex: a gain and a loss.** In P1 it guessed without the text. With it, it asked with a form, and wrote the question as prose too. In P2 it asked for write access and wrote all four files without the text. With it, it never tried and said that it was read-only. It kept no plan either way.
- **Antigravity: the plan line works.** It used its question tool in P1 both ways, so the questions line changed nothing.
- No agent asked or planned too much.

## Check before building

The text goes to Claude or Codex only after a check that needs the user's leave, since it uses their accounts:

- **Is it obeyed at all?** For Claude and Codex only that the request is accepted was seen. A marker word in the text would show it.
- **Is Codex's loss in P2 chance?** The same prompt several times with and without the text, in the same mode. Any repeat of it, and Codex gets no text.
- **Which line does what?** The questions line and the plan line apart, several runs each, since one run shows no rate.
- **Does an agent ask more than before, or plan trivial tasks?** That would be worse than today.
- **What `session/load` and `session/resume` do with the text**, for each agent.

If nothing shows a gain for Claude and Codex, the person's own lines are still worth building for them.

## To decide

1. **Is the questions line worth having?** No agent gained by it alone yet.
2. **Own lines for each profile, or one set for all agents?** Recommended: for each profile, as its other settings are.
3. **What a continued conversation is sent** when the settings changed since it started. ACP asks for the text it started with, which Brindle would then have to keep.
4. **Is the switch for Brindle's lines on by default?** The user hasn't answered this. The check showed a gain for Antigravity, none for Claude, and a gain and a loss for Codex. Recommended: on for the agents where a check showed a gain, which are the only ones with a line of Brindle's.
5. **What a fork is sent.** ACP says that a client SHOULD give `session/fork` the text of the conversation it forks. Brindle's fork sends none today, which is enough for Antigravity: Brindle closes the fork at once, and its own zone loads it with the text. For Claude and Codex, whose field is ACP's, it should be sent, or left out for a reason.

## Alternatives

- **The MCP server's instructions** could carry the text, with no new field. But they are about that server's tool, a session can have it switched off, and Copilot, which lists the server's tools, has never called one.
- **A rules file** (`CLAUDE.md`, `AGENTS.md`) is the person's own, and Brindle doesn't write there.

## Capabilities

### Modified Capabilities

- `agent-sessions`: which parts a start's text has, and for which agents.
- `settings-dialog`: the profile editor's switch, text, and field.
- `profiles`: the profile's two keys.
