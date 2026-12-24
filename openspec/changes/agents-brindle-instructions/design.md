# Design

## Context

- Antigravity 1.5.16 and later advertises `agentCapabilities._meta.antigravity.systemPrompt: {"append": true}` in its `initialize` answer. All 48 captured answers have it (1.5.16 to 1.5.27), and no other agent's does. The 1.6.1 captures don't hold that answer.
- It takes `_meta.antigravity.systemPrompt: {"append": "<text>"}` in `session/new`. Its own checks refuse other forms. A marker word in the text was obeyed (1.6.1).
- **Not known:** whether `session/load` and `session/resume` take it, whether the agent keeps the text with the conversation, and which error a refusal has.
- ACP's own `systemPrompt`, which Claude and Codex advertise, says that a client SHOULD send a load, a resume, and a fork the value that the session was created with. Antigravity's field has no such text, but the reason is the same.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| Whether the agent takes text; the field it goes in | pure, v1's names only there | `acp/v1/{decode,encode}.rs`, forms in `acp/forms.rs` (`ports R14`) |
| The text; which starts carry it; a refusal | pure reducer | `acp/reduce/instructions.rs`, called from `lifecycle.rs` (`fcis R2`) |
| The state across a core restart | pure | `acp/checkpoint/state.rs` |
| The log line | shell | `server/core/agents.rs` |

## Decisions

### 1. By the offer alone, in the agent's own form

`Initialized.instructions` is true only for `append: true` at that place. The text joins whatever else the request's `_meta` holds (`claudeCode`, when predictions are off), and a request with nothing in `_meta` is written as before.

The text is made in one function, `compose`, from what is known about the agent. Text that depends on settings or on another agent joins there (`agents-composed-instructions`). Nothing is built for that yet. The offer is also what names the tool: the only agent with this field is the one with `update_steps`.

### 2. Every start carries it, and a fork doesn't

`session/new` (a clear's too), `session/load`, and `session/resume` carry it. A load that ignores the field loses nothing, one that takes it keeps the plan, and one that refuses it is decision 3's. Leaving it out would lose the effect whenever a conversation is continued, if the agent doesn't keep the text itself.

- `session/fork` carries nothing: Brindle closes the fork at once, and its own zone loads it with the text.
- The text is today's, not a copy of what the conversation started with. The two differ only for a conversation from before this change, from another client, or from a Brindle with other words.

### 3. A refusal costs one more request

```
Instructions = NotTaken | Carried | LeftOut
```

An agent's error doesn't say that the text was why. So **any error but a login's demand**, for a start that carried it, sends the same start once more without it (`LeftOut`), and the second answer stands. That also asks once more after a refusal with another cause, which then fails with its own words.

- **Never a loop.** Only `Carried` is tried again, and the second try is `LeftOut`. The next start (a clear, a choice, one after a login, or one in a new process) is `Carried` again, since the refusal may have been of something else, or of a load alone.
- **Not once a replay has begun.** The text was accepted by then, and a second load would show the messages twice.
- **Before the other fallbacks:** a joiner started in a process of its own (`agents-shared-process`, decision 10) and a clear's restart (`agents-clear-rename`, decision 3) follow the second refusal.
- An answer that can't be read isn't a refusal, and fails as before.
- **The person** gets one notice of weight `detail` in a conversation that opened only without the text.
- The second start gets its own token for Brindle's MCP server. So `may_start` is true while a start with the text is out. The supply is kept until it is used, so the core looks for the program once more, not with every line.

### 4. The checkpoint holds the state, not the text

`instructions` is `"carried"` or `"left_out"`, and left out of the state for an agent that takes none (`process R2`). It is whole in every record, and adds 26 bytes to the largest checkpoint, which is 86,480,110 of 100,663,296.

| | What happens |
| --- | --- |
| Core restart with a start out | The new core knows whether it carried the text, so it tries again once, or not |
| Upgrade from a build before this change | The field is absent: a running agent gets nothing until it is started again |
| Brindle closed or crashed | Nothing: this is the server's |

### 5. Where a person finds it

The README has the text and who gets it. The core logs `session N: its agent is given Brindle's instructions: "…"` for each request that carries it. A start tried again without has the notice. The dump would need a client protocol change, so it says nothing.

## Risks / Trade-offs

- [One run showed the gain] → The text is two lines, and it asks for what the agent's own tool is for.
- [`session/load` and `session/resume` are untried] → Decision 3 covers a refusal. An agent that takes the request and then behaves badly isn't covered. The first real continue of an Antigravity conversation is the test, which only a person can run.
- [A newer Antigravity no longer advertises the field where 1.5.27 did] → It gets nothing, as before this change, and `core.log` has no line. The first start with 1.6.1 shows it.
- [An agent that isn't Antigravity advertises this field] → It gets a line that names a tool it may not have. None is known.
