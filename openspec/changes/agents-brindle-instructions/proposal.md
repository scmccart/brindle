# Proposal

**Depends on:** `agents-mcp-server`, whose server already tells agents when to send files. `agents-antigravity-steps` (shows `update_steps` as a plan) should land first, so that a plan that is asked for is also shown.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-23).** Asked for by the user. It has no design, specs, or tasks yet. The wording below is for the user to check.

## Why

Brindle draws an agent's questions as pages to click through, and its plan as a list above the prompt. It can only do so when the agent uses its question or plan tool. An agent that writes its questions as prose gets a wall of text to answer by hand, and one that keeps its plan to itself shows none. The agent doesn't know that it runs in Brindle, or what Brindle can show.

ACP has a place to say so: `systemPrompt` on `session/new`, for agents that advertise `sessionCapabilities.systemPrompt`.

## What Changes

**Brindle adds a few lines to an agent's own instructions when a session starts.** Never in place of them: the mode is always `append`.

### The text

> The user is talking to you in Brindle, a desktop app that shows your messages as formatted text.
>
> - When you need the user to choose or decide something, ask with your question tool if you have one. Brindle shows its questions as pages with options to click. Don't also write the questions out in your message.
> - When a task has several steps, keep its plan with your plan or to-do tool if you have one, and update it as you go. Brindle shows it above the user's input.

For an agent whose tool's name is known from a recording, the name follows in brackets: "your question tool (`AskUserQuestion`)" for Claude, and "(`ask_question`)" and "(`update_steps`)" for Antigravity. A name that hasn't been seen is left out, since a wrong one is worse than none.

Files aren't mentioned: the MCP server's own instructions cover them, for the sessions that have it.

### The setting

- An agent profile's editor shows the text as it is sent, with a switch, **on by default**, and a field for the person's own lines, which go after Brindle's.
- The switch turns off Brindle's lines alone. The person's own are sent as long as there are any.
- A change counts from the next conversation. A running one keeps what it started with.

### Which agents

| Agent | How | Seen in |
| --- | --- | --- |
| Claude | `systemPrompt`, `append` | 0.112.0 to 0.119.2 advertise it |
| Codex | `systemPrompt`, `append` | 2.12.0 to 2.17.0 advertise it |
| Antigravity | its own `_meta.antigravity.systemPrompt`; it doesn't advertise the standard field | 1.5.27 advertises `append` there; the form of what it accepts isn't recorded |
| Copilot | not possible | up to 1.0.129 advertises nothing |

- An agent that advertises neither gets nothing, and the profile's editor says that it can't take instructions. The text is never put into the person's prompt instead.
- `session/load` and `session/resume` send the text that the session started with, as ACP asks. So the session keeps it.
- If an agent refuses the text, the session starts without it, and one quiet line says so.

## Check before building

Nothing has been sent to a real agent yet, and it isn't known whether the text changes what agents do. So the first task is a live check, like the one for `send_files`: the same few prompts with and without the text, for Claude, Codex, and Antigravity. It uses the user's accounts, so it needs their leave.

- Does an agent use its question tool more often, and its plan tool?
- Does it ask **more** questions than before, or plan trivial tasks? That would be worse than today, and the text would change.
- What form does Antigravity accept?

If the text makes no difference, only the field for the person's own lines is worth building.

## Alternatives

- **The MCP server's instructions** could carry the text, with no new field. But they are about that server's tool, a session can have it switched off, and Copilot, which lists the server's tools, has never called one.
- **A rules file** (`CLAUDE.md`, `AGENTS.md`) is the person's own, and Brindle doesn't write there.
- **`override`** would drop the agent's own tool and safety instructions. Not offered.

## To decide

1. **The wording** above.
2. **On by default?** Recommended: yes, if the check shows a gain, since the text is short and in plain sight.
3. **Own lines for each profile, or one set for all agents?** Recommended: for each profile, as its other settings are.

## Capabilities

### Modified Capabilities

- `agent-sessions`: what a session's start, load, and resume carry, and what happens when an agent refuses it.
- `settings-dialog`: the profile editor's switch, text, and field.
- `profiles`: the profile's two keys.
