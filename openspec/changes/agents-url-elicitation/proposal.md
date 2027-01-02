# Proposal

**Depends on:** `agents-form-elicitation` (its `AGENT_REPLY` message, waiting map, and bounds) and `agents-question-steps` (the card's frame). Both are archived.
**Next:** nothing depends on it.

Split out of `agents-form-elicitation` by the user's decision of 2026-12-12. Designed on 2027-01-02. The user answered its four decisions the same day (design.md, "Answered by the user").

## Why

An agent can ask the person to open a web page, usually to sign in. ACP calls this URL-mode elicitation. Brindle doesn't offer it, so agents leave those sign-ins out:

- **Claude's MCP sign-in.** After `/mcp reconnect`, or for servers that the ACP client passed in, claude-agent-acp can sign in to an MCP server through the browser. It does so only for a client that offers URL mode. In Brindle such a server stays signed out, and its tools are missing.
- **Codex's MCP sign-in** sends the same request. An MCP server's own request to open a page reaches Brindle as a permission request, which can't open it.
- **Codex's `ChatGPT (device code)` login** is offered only to a client that offers URL mode. It needs no callback to the agent's machine, so it suits remotes.

## What Changes

- `initialize` declares `elicitation: { form: {}, url: {} }`.
- A URL request waits for the person, as a form does: no timeout, the same cap, and the same behaviour across a core restart, a Brindle crash, and an upgrade.
- The conversation shows a card with the message, the site, the whole address, and `Open link`, `Copy link`, and `Cancel`. `Open link` tells the agent `accept` and opens the browser.
- Once opened, the request no longer blocks the agent. A row says that the agent hasn't said it finished, until it does.
- Only `https` addresses open, and `http` ones to this machine. Others are declined, with a notice.
- For an agent on a remote, the card warns when the page ends on the remote's own localhost.
- A URL request made for a login in progress is taken too. Other requests outside a session are still refused.
- A new transcript entry and event, and an `open` action on `AGENT_REPLY`, amend client protocol 4 in place, by the user's standing decision.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: URL requests are offered, held, bounded, and ended; which addresses are taken; the scope of a login.
- `agent-zones`: the card, the rows, the keys, and the zone's status.
- `desktop-notifications`: a URL request's notification.

## Impact

- `transcript/`, `remote-protocol/`, `remote-agent/src/acp/`, and `src/agent/`. No new dependency.
- `docs/architecture/process-architecture.md` R19, whose text says that forms alone are offered.
- `docs/code-map.md`, `docs/reference/debug-hooks.md`, `docs/reference/e2e.md`, `docs/manual-checks/README.md`, and README.md.
- Not in this change: port forwarding for remotes, and ACP v2.
