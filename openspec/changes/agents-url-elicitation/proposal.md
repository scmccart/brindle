# Proposal

**Depends on:** `agents-form-elicitation` (its question card, transcript entry, `AGENT_REPLY` message, waiting map and bounds).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-12).** Split out of `agents-form-elicitation` by the user's decision of 2026-12-12: URL mode stays out of that change, which refuses it with `-32602`. It has no design, specs or tasks yet.

## Why

ACP's URL-mode elicitation lets an agent send the person to a web page: the request carries a `url`, a `message` and an `elicitationId`; the client sends the person there and answers with an action carrying no content (`accept` once the person has gone, `decline`, `cancel`); later the agent sends the `elicitation/complete` notification with the same `elicitationId` once whatever happened at the URL is done.

Agents use it today:

- **Claude's MCP server OAuth** (claude-agent-acp's `mcp-oauth.js`): when an MCP server needs a login, Claude opens a localhost callback listener of its own, sends the authorization URL as a URL-mode elicitation, waits for the callback, and sends `elicitation/complete`. A client that doesn't declare `elicitation.url` gets no such request, so the MCP server stays unauthenticated in a Brindle session and its tools are missing.
- **Codex** forwards MCP servers' URL-mode elicitations to the client.

## What Changes (to design)

- Declaring `elicitation: { form: {}, url: {} }` in `initialize`, and holding a URL-mode request as `agents-form-elicitation` holds a form: the same waiting map and cap, the same restart and upgrade guarantees, the same cancel and withdrawal paths.
- How the question card shows a URL request: the message, the full URL's host shown plainly, an Open button that opens it in the person's browser (the platform's opener seam), and a Decline; what `accept` means (sent when the person opens it, or when they say they are done).
- The waiting state after `accept` until `elicitation/complete` arrives, what the card shows meanwhile ("Waiting for the browser…"), and what happens when `complete` never comes, or comes for an id the core doesn't hold.
- What the transcript entry and `AGENT_REPLY` gain (a URL variant of the asked form; an open action carrying no values), as additive amendments of protocol 4 if it is still unreleased, else a new version.

## Open questions

- **Remote agents** (`brindle-remote`): Claude's callback listener runs on the remote machine's localhost, which the local browser can't reach. Does Brindle forward the port (the transport has SSH), show a warning that the login can't finish from this machine, or refuse URL mode for remote sessions?
- **URL safety:** a URL from an agent can be a phishing page. Which schemes are allowed (only `https`, plus `http` to `localhost` and `127.0.0.1`?), how plainly the host is shown, whether a host that differs from what the message names is flagged, and whether the link confirmation Brindle already shows for terminal links is reused.
- **The wait for `complete`:** whether the card offers a way out while it waits (a Cancel answering nothing more, since the request was already answered), and whether a waiting URL request blocks the turn as a form does.
- **Reuse:** which parts of `agents-form-elicitation`'s card, entry, message and bounds carry over unchanged, and which new outcome values (opened, completed) the entry needs.
- **Notifications:** whether a URL request raises the same "needs an answer" notification.
