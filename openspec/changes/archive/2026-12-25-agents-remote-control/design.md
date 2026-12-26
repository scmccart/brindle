# Design

## Context

See proposal.md for the motivation and for what each agent offers. What shapes the approach, checked against a capture of claude-agent-acp 0.119.2 (capture-notes.md) and its public source at 0.119.0, 0.119.2, and 0.120.0, whose Remote Control files are the same:

- It connects Remote Control at start-up when Claude Code asks for it, and reports it once. With `clientCapabilities.session.notices` it sends `{"sessionUpdate": "notice", "severity": "info", "title": "Remote Control connected", "description": "Continue this session from … <url>\nRun /remote-control off to disconnect."}`. Without it, the same words come as an `agent_message_chunk` in a block quote, which is what Brindle shows today.
- It serves `/remote-control [name | off]` as a prompt of that one text. The reply is an agent message with no `messageId`: "Remote Control is active. …<url>…", "Remote Control is off. …", "Could not start Remote Control: …", or "Could not stop Remote Control: …" (the last two from the source, not captured). While Claude works, or another such command runs, the prompt is refused with a JSON-RPC error (-32600), "Invalid request: Remote Control can't be changed while Claude is working. …".
- A `session/cancel` during the command ends it `cancelled` with no message, and whether it had connected or disconnected isn't said.
- It reports no state, so there is nothing to ask. Remote Control ends when the adapter replaces Claude Code's query: a rewind, a continue, a sign-out, or a provider change. If Claude Code asked for it, the adapter then connects again on its own and sends the notice again. After a rewind the capture has the notice after the answer; the source starts the connection before the answer, so either can come first. After the user turned it off, a restart leaves it off.
- It leaves its own command out when the person has a command of that name.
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
`SESSION` in `acp/v1/encode.rs` gains `"notices":{}`. `acp/v1/decode.rs` reads `notice` into `forms::Update::Notice(AgentNotice { level, title, description })`. An unknown severity reads as information. The reducer adds `Entry::Notice` with weight `normal`, its text the title, then the description on the next line, cleaned and cut at the bounds other notices have. One for a subagent's session goes to that subagent's log. A notice with neither text says nothing and is ignored, and one for a session that isn't known is dropped, as any update is.

This moves everything claude-agent-acp says beside its conversation from chat text to notice lines, which is what the ACP capability is for. Found in its source, besides hook messages and MCP start-up failures:
- "Task stopped by user", the fallback from Auto mode, fast mode's changes, and "Some subagent history is not available", which it sends to no client without the capability.
- A model's refusal and fallback, which came as an AIR advisory failure and now comes as a warning notice.
- An `informational` message of level `info` was chat text and is now not sent at all. That is the adapter's choice for clients that take notices.

ACP's notices are live events and never history, so one that comes while a continue's replay isn't shown is added as at any other time. One the kept log already has, with the same level and text, is counted with the replay instead: an agent that replayed its notices, against the protocol, or says the same at every load (Claude's "Some subagent history is not available") has it there once. The cost is that a failure said again at such a load isn't shown a second time.

Nothing in Brindle reads the words of the quoted form. An adapter older than the capability, and the recorded logs, still send it, and it stays an agent message. An entry with no message id, in either form, doesn't count as standing between a cursor and its prompt (`cursors.rs`).

*Rejected:* recognizing the block quote in the message text. The adapter's wording for clients without the capability is presentation, and it sits inside the model's message stream.

### 2. The state is the server's, as one closed enum
`brindle-transcript` gains:

```rust
pub enum RemoteControl { Off, On { link: Option<RemoteLink> }, Changing { on: bool } }
```

and `Event::RemoteControl { state: Option<RemoteControl> }`; left out, nothing is known. It is session state like the goal: last value wins, it is in every replay and page, and it is checkpointed. "On, with an error" and "off, with a link" can't be written (`types R1`).

`RemoteLink` holds only an `https` URL whose host is exactly `claude.ai`: no user, port, trailing dot, or other host, and no character outside a URL's (a backslash reads as `/` in a browser), at most 2 KiB. Both sides build it by the one rule, so a link that isn't one reads as none whoever sent it. Its `Debug` doesn't show it.

Whether the agent **offers** Remote Control is not stored: it is whether the kept commands hold a `remote-control` whose hint has the word `off` (`offers_remote_control`, in `brindle-transcript`, so both sides agree). The name alone isn't enough: a person's own command of that name takes the adapter's place, and pressing a button must not run it. Two facts that could disagree aren't kept twice.

### 3. How the server reads it
A pure module, `acp/remote_control.rs`, holds the agent's words and two functions:
- `of_notice(title, description)`: on for the title `Remote Control connected`, else nothing.
- `of_reply(text)`: on for text starting `Remote Control is active.` (or the one sentence that says Claude Code gave no link), off for `Remote Control is off.`, unchanged for `Could not start Remote Control:` and `Could not stop Remote Control:`, else nothing. Whole sentences: "Remote Control is offline" isn't off.

The link is the first `https://claude.ai` URL in the text, without the punctuation after it.

A connected notice sets the state and adds **no** entry: the indicator replaces it. Everything else, "Could not start Remote Control" included, stays an entry.

The state goes back to unknown when what held the connection ends. The adapter's new connection may be reported before or after the answer to what ended the old one, so in each case the old state is forgotten before the new notice can be read, or the notice is told apart:

| What ends it | Forgotten | A notice before the answer |
| --- | --- | --- |
| The agent's process (an exit, a loss, a failed handling) | with the process | none can come |
| A continue (`session/resume`, `session/load`) | with the old process, before the new one is started | is the state, also during a load's replay, since ACP's notices aren't replayed |
| A clear | as its `session/new` goes out | names the new session and is the state, kept through the cut; one naming the old session is ignored |
| A rewind | at its answer, since a refused one changes nothing | marks the rewind that is out, whose answer then leaves the state |
| A login the agent needs | as it asks | none can come |

A rewind whose answer is lost or can't be read may have rewound, so it forgets too.

*Rejected:* keeping `On` across those. It would claim a link that no longer works. *Also rejected:* forgetting at a rewind's request: a refused rewind ("the agent is busy") would then show a live connection as unknown.

A person who **types** `/remote-control` gets an ordinary turn, shown as today. At its end the server reads the answer from the log with the same function, so the indicator follows: an answer it knows sets the state; a refusal in words, or a JSON-RPC error, leaves it; anything else makes it unknown, an answer that can't be read included, and a cancelled one says so in a notice.

### 4. Turning it on and off is a request that is no turn
The plan of 2026-12-22 had a second kind of turn. The reducer has since gained the shape this needs: a rewind is an awaited request that is no turn, holds prompts back, and survives a core restart. A change of Remote Control is the same, so nothing that follows turns (the working state, a finished turn's notification, the quota watch, the usage ledger) has to learn of a turn that isn't one.

A client sends `AGENT_REMOTE { req, session, on }`. The reducer sends `session/prompt` with `/remote-control` or `/remote-control off`, awaited as `Purpose::RemoteControl(Change)`. While it is out:
- the state is `Changing { on }`, no user message is added, and the turn stays as it was;
- the agent's message chunks **without a message id** are collected, up to 4 KiB, and not logged. The command's answer never has an id. One with an id is Claude writing on its own, as about a background command that finished, with no prompt out and no word that it works: it is the conversation's, and is logged whole. So is what an agent says in a turn of its own that it reports. The answer has no id, so the open message ends as the change goes out and as it is answered: nothing after it is joined to what came before it;
- **a prompt is never consumed or reordered.** One from a client waits in the slot, as behind a rewind, and is sent once the change is over, however it ended. A prompt already waiting goes first: the change is refused. A held one stays held. Send now is refused, as while the agent isn't ready;
- a clear, a rewind, a fork, and a retry are refused.

At its answer:

| Answer | State | Shown |
| --- | --- | --- |
| "is active", "is off" | that | nothing |
| "Could not start", "Could not stop" | as it was before | its words, a warning |
| A JSON-RPC error with no words before it | as it was before | the error's words, a warning |
| The same, after a stop | unknown | that it may be on or off, with the error's words, a warning |
| The opposite of what was asked, and nothing after it | unknown | a warning that it answers another change |
| Other words, more than 4 KiB, or an answer that can't be read | unknown | its words, or why, a warning |
| Nothing said, or cancelled | unknown | a warning that it may be on or off |

The earlier state comes back only when the agent said it changed nothing. The first plan brought it back after any answer it couldn't read, which could leave "on" after an `off` that had worked.

**Stop** during a change sends `session/cancel` once and holds a waiting prompt, as any stop does. The agent's answer still ends the change: Claude's adapter answers `cancelled`, with nothing of what came of it, so the state is then unknown and a notice says so.

**A second stop** ends a change the agent doesn't answer, as it ends the agent's own turn (`agents-stop-own-turn`): the adapter answers a cancel only once its call to Claude Code returns, which may be never, and until then every prompt waits. The agent is asked once more, and the change is over as if answered cancelled. The timing rule is the same: a stop within a second of the last is the same press, and Brindle sends one stop for a held key. One press stops the agent's own turn and a change together, and a second ends both. After a core restart the next stop counts as the second.

The late answer to such a change is to no request. Its words, when they say it is on or off and nothing is out that they could answer, are left out of the log and set nothing; when they contradict the state known by then, it is unknown. With another change out they could pass for its answer, so a change takes only the answer that says what it asked for: Claude's adapter never says "is off" to a connect, nor "is active" to `off`. A typed command is read by the same rule.

Escape and `agent_cancel` (Stop Agent Turn in the palette) send the stop while the state is changing. The zone shows no Stop button then, since no turn runs, unless the agent's own turn does: nothing visible says that escape ends the change.

It is refused, with the reason and without asking the agent, when the agent doesn't offer the command, isn't ready, or is working. The adapter refuses the command during a turn too, so a race ends in the error above.

*Rejected:* an ordinary prompt from the client. It would put a command and its answer into the conversation at each press, and leave the client to parse text (`fcis R1`).

### 5. The wire
`AGENT_REMOTE` is message 83, the next free client number, and `WELCOME` gains `remote`, set only on a connection that negotiated 4. Protocol 4 is amended in place by the user's standing decision as its only consumer. The message and the field are additive: an older core never sets `remote`, and Brindle then offers no change and shows no button. The event isn't, for an older Brindle or an older core (see the risks). Transcripts pin the message both ways, the welcome with and without `remote`, and the event's forms (`process R4`–`R6`).

### 6. Restart, crash, and upgrade
- **Core restart or upgrade:** the state is in the log's record and the change that is out beside it, with what was heard before it, what the agent has said, and whether it was stopped. So an answer that arrives afterwards is still read and still not logged. A checkpoint where the two disagree is refused, as for a message given to a turn. The checkpoint's counted bound grows by 12,544 bytes.
- **Output lost in a restart:** a change's answer may be in it, so the state is unknown, with a notice, and a waiting prompt goes on.
- **Brindle crash:** nothing; the replay carries the state.
- **Holder:** unchanged (`process R1`).

### 7. The indicator
`src/agent/model/remote.rs` (pure) maps offered, state, connection support, and working to what is drawn: the button's look, its menu rows, and why a row is disabled. The view draws it after the last option in the prompt input's bottom row, as an outline button of the options' size, with no chevron, as in the mockup.

| State | Button | Menu |
| --- | --- | --- |
| On, with a link | `Remote`, with the dot | "Remote Control connected": Open Session Link, Copy Session Link, Turn Off |
| On, no link | `Remote`, with the dot | "Remote Control connected": Turn Off |
| Off or unknown | `Remote`, muted, no dot | "Remote Control": Turn On |
| Changing | `Remote`, muted, with a spinner | none |
| Not offered, or an older server | not drawn | |

While the agent works, Turn On and Turn Off are disabled and say so. Opening a link goes through the seam that opens links today. The palette gets Turn Agent Remote Control On, Turn Agent Remote Control Off, and Copy Remote Control Link, each only when it applies. The link isn't written to Brindle's log or to the dump, which says `remote=on|off|changing|unknown`.

Off and unknown are drawn alike, and only their accessible names differ: "Remote Control, not connected", and "Remote Control" alone, which claims nothing. While the request for a change isn't answered, a second press asks nothing. A menu open as the state starts to change closes and gives the focus back.

In a narrow zone the button wraps with the options, by the row's existing behaviour.

### Layers
Pure: `acp/remote_control.rs`, the reducer's step (`acp/reduce/remote.rs`), `src/agent/model/remote.rs`. Shared: the event, the link's rule, and whether it is offered (`transcript`), and the message (`remote-protocol`). Shell: the core passes the request on, and the view draws the model. No platform seam changes.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The button and its menu | Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu, as Brindle's option buttons use it | no chevron, as in the mockup the user approved on 2026-12-22 |
| The dot | Avatar's badge, https://ui.shadcn.com/docs/components/avatar, in its `primary` colour | approved gap G48: on a button. In the mockup the user approved on 2026-12-22, whose colours stand in for the theme's |
| A narrow zone | the prompt input's footer, whose options wrap | the approved mockup hides the word below 460 px and keeps the dot; the button wraps whole, word and all, as the options do |
| Changing | Spinner, https://ui.shadcn.com/docs/components/spinner | none |
| Notice lines | today's notice line | none |

## Questions for the user (answered)

**1 was taken as recommended without asking (2026-12-22):** (a), Claude only. 2 was answered by the user (2026-12-22): (a), always there, muted while off.

1. **Copilot.** (a) Claude only now; (b) Copilot too, whose `/remote on` success reply nobody has captured because the account's policy is off. **Recommended: (a).** The state, the wire, and the button are the same for both, so Copilot is one more entry in `acp/remote_control.rs` once a reply is captured.
2. **The button while Remote Control is off.** (a) Always there, muted, when the agent offers it; (b) only while connected, with Turn On in the palette alone. **Recommended: (a).** The first request was for a toggle, and a button that appears only once it's on can't be one.

The specs are written to the recommendations.

## Risks / Trade-offs

- [The adapter's words change] → The notice or the reply is then shown as text, and the button stays off: visible, never wrong about being on. The captures pin today's words.
- [The connection drops and nothing says so] → The button can say connected when the phone can't reach the session. No agent reports it, so the design only clears what is known to end it. The same holds for a query the adapter replaces without Brindle having asked (a provider change).
- [Agents send other notices once it's declared] → They become notice lines, which the `[agent] transcript` setting can hide at `quiet` when they are information.
- [The refusals' words and the answer without a link weren't captured] → They come from the source, the same in three versions. If they differ, they are shown as warnings and the state is unknown.
- [An older Brindle attached to a new core] → It refuses the event it doesn't know, so it can't show a session whose Remote Control is known (the conversation is whole on the server). Accepted under the user's standing decision that protocol 4 is amended in place, as its only consumer.
- [An older core after a newer one, a downgrade] → It can't read a checkpoint that has the state. Accepted under the same decision. The other way round works: an older checkpoint reads as unknown.
- [Several sessions in one agent process, and a sign-out] → Only the session that was told to log in forgets its state. One beside it, a fork say, keeps its dot until its own next request fails. What the adapter does to the other sessions isn't captured.
- [A second stop ends a change the agent is still making] → Claude's adapter holds later prompts back until its call returns, so the next prompt may wait there, as a turn that can be stopped. The state is unknown, and never claimed.
