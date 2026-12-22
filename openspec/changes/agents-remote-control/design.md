# Design

## Context

See proposal.md for the motivation and for what each agent offers. What shapes the approach:

- claude-agent-acp 0.119.0 connects Remote Control at start-up when Claude Code asks for it, and reports it once. With `clientCapabilities.session.notices` it sends `{"sessionUpdate": "notice", "severity": "info", "title": "Remote Control connected", "description": "Continue this session from … <url>\nRun /remote-control off to disconnect."}`. Without it, the same words come as an `agent_message_chunk` in a block quote, which is what Brindle shows today.
- It serves `/remote-control [name | off]` as a prompt. The reply is an agent message: "Remote Control is active. …<url>…", "Remote Control is off. …", "Could not start Remote Control: …", or "Could not stop Remote Control: …". It is never an error.
- It reports no state, so there is nothing to ask. Remote Control ends when the adapter replaces Claude Code's query, such as after a rewind, and nothing says so unless it starts again on its own.
- The session's options are drawn from what the server reports, never from what the user pressed ("A session option shows what the server reports"). This change follows that.

## Goals / Non-Goals

**Goals:**
- One place that says whether Remote Control is on, and gives its link.
- No claim Brindle can't support: a state it hasn't heard is not shown as on.
- A structured signal from an agent can later replace the reading of text without changing the zone or the wire.

**Non-Goals:**
- Detecting that a connection dropped later. No agent reports it.
- A table of commands for several agents. There is one entry today, in one module.

## Decisions

### 1. Declare `session.notices`, and keep every notice as an entry
`SESSION` in `acp/v1/encode.rs` gains `"notices":{}`. `acp/v1/decode.rs` reads `notice` into a new `forms::Update::Notice { severity, title, description }`. An unknown severity reads as information. The reducer adds `Entry::Notice` with the severity as its level and weight `normal`, its text the title, then the description on the next line, cleaned and cut at the bounds other notices have. A notice from a session that isn't known is dropped, as any update is.

This moves hook messages and MCP start-up failures from chat text to notice lines as well, which is what the ACP capability is for.

*Rejected:* recognizing the block quote in the message text. The adapter's wording for clients without the capability is presentation, and it sits inside the model's message stream.

### 2. The state is the server's, as one closed enum
`brindle-transcript` gains:

```rust
pub enum RemoteControl { Off, On { link: Option<String> }, Changing { on: bool } }
```

and `Event::RemoteControl { state: Option<RemoteControl> }`; left out, nothing is known. It is session state like the goal: last value wins, it is in every replay, and it is checkpointed. "On, with an error" and "off, with a link" can't be written (`types R1`).

Whether the agent **offers** Remote Control is not stored: it is whether the kept commands hold `remote-control`. Two facts that could disagree aren't kept twice.

### 3. How the server reads it
A pure module, `acp/remote_control.rs`, holds the command's name and two functions:
- `of_notice(title, description)`: `On` for the title `Remote Control connected`, else `None`.
- `of_reply(text)`: `On` for text starting `Remote Control is active`, `Off` for text starting `Remote Control is off`, else `None`.

The link is the first `https://` URL whose host is `claude.ai`. Any other link is left out, so text in a reply can't make the button open some other site.

A connected notice sets the state and adds **no** entry: the indicator replaces it. Everything else, "Could not start Remote Control" included, stays an entry.

The state goes back to unknown when the agent process ends, when a conversation is cleared or rewound, and when a continue starts, because each replaces the query that held the connection. If Remote Control starts again on its own, its notice sets it.

*Rejected:* keeping `On` across those. It would claim a link that no longer works.

### 4. Turning it on and off is a control turn
A client sends `AGENT_REMOTE { req, session, on }`. The reducer sends `session/prompt` with `/remote-control` or `/remote-control off`, as a turn whose kind is `TurnKind::RemoteControl { on }` beside today's prompt turn. While it runs:
- the state is `Changing { on }`, and no user message is added;
- its agent message chunks are collected, up to 4 KiB, and not logged;
- a prompt from a client waits in the slot, as during any turn.

At its answer, `of_reply` gives the new state. When it gives none, the previous state comes back and the collected text is added as a warning notice, so a refusal ("disabled by policy") is always seen. An error or an agent exit does the same with its own words.

It is refused, with the reason and without asking the agent, when the agent doesn't offer the command, isn't ready, or is working. The adapter refuses the command during a turn too.

A person who **types** `/remote-control` gets an ordinary turn, shown as today; the server reads its reply with the same function, so the indicator follows.

*Rejected:* an ordinary prompt from the client. It would put a command and its answer into the conversation at each press, and leave the client to parse text (`fcis R1`).

### 5. The wire
`AGENT_REMOTE` takes the next free message number, and `WELCOME` gains `remote`, set only on a connection that negotiated 4. Protocol 4 is amended in place by the user's standing decision as its only consumer. The new event and field are additive: an older core never sets `remote`, and Brindle then offers no change and shows no button. An older client skips an event kind it doesn't know. Transcripts pin the message, the welcome with and without `remote`, and the event's four forms (`process R4`–`R6`).

### 6. Restart, crash, and upgrade
- **Core restart or upgrade:** the state and the turn's kind are in the checkpoint, so a control turn's answer that arrives afterwards is still read and still not logged. Collected text is checkpointed with the turn.
- **Brindle crash:** nothing; the replay carries the state.
- **Holder:** unchanged (`process R1`).

### 7. The indicator
`src/agent/model/remote.rs` (pure) maps offered, state, connection support, and working to what is drawn: the button's label, dot, menu rows, and why a row is disabled. The view draws it after the last option in the prompt input's bottom row.

| State | Button | Menu |
| --- | --- | --- |
| On, with a link | `Remote`, with the dot | "Remote Control connected": Open Session Link, Copy Session Link, Turn Off |
| On, no link | `Remote`, with the dot | "Remote Control connected": Turn Off |
| Off or unknown | `Remote`, muted, no dot | "Remote Control": Turn On |
| Changing | `Remote`, muted, with a spinner | none |
| Not offered, or an older server | not drawn | |

While the agent works, Turn On and Turn Off are disabled and say so. Opening a link goes through the seam that opens links today. The palette gets Turn Agent Remote Control On, Turn Agent Remote Control Off, and Copy Remote Control Link, each only when it applies. The link isn't written to Brindle's log or to the dump, which says `remote=on|off|changing|unknown`.

In a narrow zone the button wraps with the options, by the row's existing behaviour.

### Layers
Pure: `acp/remote_control.rs`, the reducer's step, `src/agent/model/remote.rs`. Shared: the event (`transcript`), the message (`remote-protocol`). Shell: the core passes the request on, and the view draws the model. No platform seam changes.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The button and its menu | Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu, as Brindle's option buttons use it | none |
| The dot | Avatar's badge, https://ui.shadcn.com/docs/components/avatar | Brindle addition: on a button. In the mockup the user approved on 2026-12-22 |
| Changing | Spinner, https://ui.shadcn.com/docs/components/spinner | none |
| Notice lines | today's notice line | none |

## Questions for the user (answered)

**1 was taken as recommended without asking (2026-12-22):** (a), Claude only. 2 was answered by the user (2026-12-22): (a), always there, muted while off.

1. **Copilot.** (a) Claude only now; (b) Copilot too, whose `/remote on` success reply nobody has captured because the account's policy is off. **Recommended: (a).** The state, the wire, and the button are the same for both, so Copilot is one more entry in `acp/remote_control.rs` once a reply is captured.
2. **The button while Remote Control is off.** (a) Always there, muted, when the agent offers it; (b) only while connected, with Turn On in the palette alone. **Recommended: (a).** The first request was for a toggle, and a button that appears only once it's on can't be one.

The specs are written to the recommendations.

## Risks / Trade-offs

- [The adapter's words change] → The notice or the reply is then shown as text, and the button stays off: visible, never wrong about being on. Fixtures from a live capture pin today's words.
- [The connection drops and nothing says so] → The button can say connected when the phone can't reach the session. No agent reports it, so the design only clears what is known to end it.
- [Agents send other notices once it's declared] → They become notice lines, which the `[agent] transcript` setting can hide at `quiet` when they are information.
