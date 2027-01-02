# Design: agents-url-elicitation

## Context

ACP v1's `elicitation/create` has two modes. `agents-form-elicitation` built form mode. This change builds URL mode: the agent asks the person to open a web page, usually to sign in.

How it works today:

- `initialize` declares `"elicitation":{"form":{}}` (`remote-agent/src/acp/v1/encode.rs:81`).
- The decoder reads a URL-mode request as `Elicitation::Url` and reads nothing else of it (`remote-agent/src/acp/v1/decode.rs:142-195`). The reducer answers `-32602`, and answers a request-scoped one `-32601` (`remote-agent/src/acp/reduce/question.rs:625`).
- `elicitation/complete` is a notification Brindle ignores (`NotificationKind::Other`).

What the protocol says (ACP's elicitation page, read 2027-01-02, and `agent-client-protocol-schema` 1.22.0, `src/v1/elicitation.rs`):

- `accept` means the person agreed to open the URL. It doesn't mean that the page's work is done.
- The client MUST show the full URL and the target host before it asks for consent, and MUST NOT open or prefetch the URL without it. It SHOULD highlight the domain and warn about ambiguous ones, such as Punycode.
- The agent MAY send `elicitation/complete`, which carries only the `elicitationId`. The client MUST ignore an id it doesn't know or that is already complete.
- A request is scoped to a session, or to a request of the client's, such as a login.

What the agents do (read in the installed adapters, not run):

| Agent | What it sends | `complete` |
|---|---|---|
| claude-agent-acp 0.119.2, MCP sign-in (`dist/mcp-oauth.js`) | `Authenticate with MCP server NAME`, outside any turn: after `session/new` for servers the ACP client passed, and after `/mcp reconnect` for the person's own servers | Sent when the login ends, **whether it worked or not**, or after 10 minutes. If the login ends before the person answers, `complete` comes first and then `$/cancel_request`. None after a decline |
| codex-acp 2.12.0, MCP sign-in (`dist/index.js:42464-42515`) | The same message | Sent when the login ends, worked or not |
| codex-acp 2.12.0, an MCP server's own URL request (`:42157-42211`) | Today, with `url` undeclared, a permission request `MCP server requests to open a URL`; with it, URL mode | None found |
| codex-acp 2.12.0, `ChatGPT (device code)` login (`:44592-44615`) | A **request-scoped** URL request, for the `authenticate` in flight: `Sign in to ChatGPT and enter this code: CODE`. The method is offered only to a client that declares `url` (`:42415-42431`) | Always sent at the end, after a decline too |

So `complete` is not a success, may never come, and may come first. Declaring `url` also makes Codex offer a login that needs request scope.

## Goals / Non-Goals

**Goals:**

- Hold a URL request as a form is held: no timeout, and no answer but the person's.
- Show the whole address and its host before the page is opened, and open only on a press.
- Say honestly what is known after the page was opened.
- Make Codex's device-code login work.

**Non-Goals:**

- Forwarding a port from a remote. Nothing in Brindle forwards ports today. Decision 7 warns instead.
- Form mode scoped to a request. It is still answered `-32601`.
- Opening a page in a browser of Brindle's own.
- ACP v2. `agents-acp-v2` maps its own requests onto these types.

## Layer map

| Part | Layer | Where |
|---|---|---|
| `LinkUrl`, its parser, `site`, `warnings` | pure, whole module | `transcript/src/link.rs` (new; joins `PURE_MODULES`) |
| `Entry::LinkRequest`, `LinkState`, `Event::LinkStep`, their fold | pure | `transcript/src/event.rs`, `fold.rs` |
| `Reply::Open` | pure codec | `remote-protocol/src/client.rs` |
| `Elicitation::Url(AskedLink)`, `NotificationKind::ElicitationComplete`, the `initialize` line | pure | `remote-agent/src/acp/forms.rs`, `acp/v1/` |
| Waiting and opened links, every path that ends one | pure reducer | `remote-agent/src/acp/rpc.rs`, `acp/reduce/link.rs` (new) |
| Routing in a shared process | pure | `remote-agent/src/acp/share.rs` |
| Checkpoint, bounds | pure | `acp/checkpoint/state.rs`, `acp/limits.rs` |
| What the card and row say | pure model | `src/agent/model/link.rs` (new) |
| Sending the reply, then handing the page to the opener | shell | `src/agent/mod.rs`, with `src/links.rs`'s opener |
| The card and the row | view | `src/agent/view/link.rs` (new) |

No crate reference changes (`ports R1`, `R3`): `brindle-transcript` may not name a `url` crate, so the small parser is its own. Only `acp/v1/` reads ACP's field names (`ports R14`). There is no new platform seam: the opener exists (`ports R4`).

## Decisions

### 1. An entry kind of its own

A URL request has no fields, and a form has no address, so they are two entry kinds and not one with optional parts (`types R1`, `R2`).

```rust
pub enum Entry {
    // …
    LinkRequest { call: Option<String>, message: String, site: String, state: LinkState },
}
pub enum LinkState {
    Waiting { url: LinkUrl },     // no one has answered
    Opened { url: LinkUrl },      // answered `accept`; the agent hasn't said it finished
    Ended(LinkEnd),               // keeps no address
}
pub enum LinkEnd { Finished, Declined, Cancelled, Withdrawn, Unconfirmed }
pub enum LinkStep { Opened, Ended(LinkEnd) }
// Event::LinkStep { id: EntryId, step: LinkStep }
```

- An ended request can't hold an address, so a sign-in's address leaves the log as the sign-in ends. `site` (the host, with its port when one is written) stays, to read the row by.
- `LinkUrl` is made only by its parser (decision 5), on decoding too (`types R6`).
- The fold takes `Opened` only from `Waiting`, and nothing from `Ended`. A step that doesn't fit changes nothing.
- The elicitation id, the request id, and the scope are not in the entry. They are the core's (decision 3).

`CardButtons` gains no arm. `agents-question-steps` (decision 13) kept a place there for this change, but `CardButtons` is worked out from a form and its draft, which a link request has neither of. The two cards share the frame.

### 2. `accept` is sent on the press, and the page opens after it

`Open link` sends `AGENT_REPLY` with the action `open`. The core writes `accept`, records `Opened`, and answers `OK`. Brindle then hands the address to the opener.

- This is what ACP says `accept` means. Codex's device-code login needs it to go on.
- Opening after the `OK` means that a request the agent has just withdrawn opens no page.
- If the opener fails, the window's notice line says so, as for Remote Control's link (`src/agent/mod.rs`, `remote_act`), and the row still offers `Open again` and `Copy link` (`railway R6`). The `accept` stands.
- Waiting for the opener before `accept` was rejected: the opener answers only when its program has finished, and some browsers stay in the foreground.
- `Copy link` answers nothing. It puts the address on the clipboard.

### 3. What the core holds

`Ask` gains `Link { elicitation: ElicitationId, scope: LinkScope }` with `LinkScope::{Session, Login}`. `Rpc` gains `opened: BTreeMap<EntryId, OpenedLink>` for requests already answered whose `complete` may come.

| What happens | A waiting link | An opened link |
|---|---|---|
| `Open link` | `accept`; `Opened` | refused: already answered |
| `Cancel` on the card | `decline`; `Declined` | – |
| `elicitation/complete` with its id | `cancel`; `Finished` | `Finished` |
| `$/cancel_request` with its id | `cancel`; `Withdrawn` | ignored: the request is answered |
| The turn is stopped | `cancel`; `Cancelled` | stays opened |
| `Cancel login`, or the login ends (scope `Login`) | `cancel`; `Cancelled` | `Unconfirmed` |
| The entry leaves the log (trim, clear, rewind) | `cancel` | its id is forgotten |
| The session's ACP handling fails | `cancel`; `Cancelled` | `Unconfirmed` |
| The agent exits or is hung up | `Cancelled`, answered to no one | `Unconfirmed` |
| More than the cap | `cancel`; `Cancelled`, with the notice forms have | the oldest becomes `Unconfirmed` |

- Waiting links share the cap of 16 with permission requests and forms (`MAX_WAITING`, `rpc.rs:25`). Opened links have a cap of 16 of their own (`process R9`), since Codex may never send `complete`.
- A waiting link blocks the turn as a form does. An opened one doesn't: the agent has its answer.
- A request whose `elicitationId` is already waiting or opened in the session is answered `-32602`. ACP says ids are unique.
- `complete` for any other id changes nothing.
- `Reply::Open` on a form, and `Reply::Submit` on a link, are refused with an error, and nothing is sent to the agent.

### 4. The wait after `accept` has no timer

The row says that the page was opened and that the agent hasn't said it finished. It stays so until one of decision 3's events. Brindle doesn't time out: it can't know what the page does, and no one waits on the row. It needs no way out, since it holds nothing up.

`Finished` is the word for `complete`, never `Signed in`: both adapters send it after a failed login too. The agent's own messages say how it went.

### 5. Which addresses may be opened

`LinkUrl::parse(text) -> Result<LinkUrl, LinkProblem>` is pure and total (`railway R5`). It takes:

- `https` to any host;
- `http` only to this machine: `localhost`, `127.0.0.0/8` in plain dotted form, or `[::1]`.

It refuses, with a closed `LinkProblem`: another scheme (`Scheme`), `http` elsewhere (`NotSecure`), a name or password before the host (`UserInfo`), a space, a control character, a `\`, or any character that isn't ASCII (`Characters`), an empty or malformed host or port (`Host`), and more than 8 KiB (`TooLong`).

A refused address is answered `decline` with a notice saying why, as a form that Brindle can't show is (`agents-form-elicitation`, decision 4). The notice names no address but for the scheme. Requests that can't be read get `-32602`, as now.

`warnings(url, place) -> Vec<LinkWarning>` is pure:

- `Lookalike`: a label of the host starts with `xn--`.
- `OtherMachine { port }`: decision 7.

Brindle doesn't compare the host with the names in the message. It can't tell a right name from a wrong one, and a check that misses would read as an approval.

The link confirmation of `src/link_confirm.rs` isn't shown on top: the card is the confirmation, and shows more.

### 6. The address stays out of other places

A sign-in's address can carry a state that is good for one use. It is opened with `links::open_unnamed` (`src/links.rs:429`), which keeps it out of Brindle's log and of notices. The zone's dump and notifications name the site alone. The address is in the session's transcript and checkpoint until the request ends, which is what lets another client show it.

### 7. Remote agents: warn, and still open (approved)

For Claude's MCP sign-in the agent listens on its own machine's localhost, and the page sends the browser there at the end. For an agent on a remote, this machine's browser doesn't reach it.

Brindle can see that in most addresses: an OAuth address names its callback in `redirect_uri`. When the zone's host is `Host::Remote` (`src/server/host.rs:18`), and the address itself or its `redirect_uri` is on a loopback host, the card shows a warning with the port and the remote's name. `Open link` still works: the person may have forwarded the port, and device-code pages need no callback.

An address with no `redirect_uri` gets no warning.

### 8. Request scope: only for Brindle's own login (approved)

A URL request scoped to the `authenticate` in flight is held with scope `Login`. Any other request scope, and every request-scoped form, is still `-32601`. This amends the user's decision of 2026-12-12, which was made for forms. Without it, declaring `url` would make Codex offer `ChatGPT (device code)`, and that login would always fail.

- The card shows in the conversation, as any entry does, with the login row under it still saying that the agent is logging in.
- Such a link doesn't touch the turn. Instead the fold keeps the waiting link entries' ids, and `Transcript::activity` (`transcript/src/fold.rs:1142`) gives `blocked` for `LoggingIn` while one waits.
- The message holds the code, so the opened row keeps the message in full.

### 9. Routing in a shared process

In `share.rs`'s `line_key`:

- a URL request with a `sessionId` goes to that session, as now;
- one with a `requestId` of Brindle's goes to the member that owns the id's `Slot`. Today it goes to every member, and each would answer it;
- one whose `requestId` no member owns is answered once, `-32601`, as an elicitation for an unheld session is answered once (`unowned_answer`);
- `elicitation/complete` goes to every member, since it names no session. A member that doesn't hold the id does nothing.

### 10. What the person sees

A waiting request:

```
┌──────────────────────────────────────────────────────────┐
│ Authenticate with MCP server linear                      │
│ Claude asks to open this page in your browser.           │
│ ┌──────────────────────────────────────────────────────┐ │
│ │ mcp.linear.app                                       │ │
│ │ https://mcp.linear.app/authorize?response_type=code& │ │
│ │ client_id=…&redirect_uri=http%3A%2F%2Flocalhost%3A33… │ │
│ └──────────────────────────────────────────────────────┘ │
│ ⚠ This page ends on A8                                   │
│   It sends your browser to localhost:33418 on A8, which  │
│   this machine may not reach. Forward that port first.   │
│                                                          │
│ Cancel                         [Copy link]  [Open link]  │
└──────────────────────────────────────────────────────────┘
```

(The address is whole on the card; the `…` above only saves room here.) The lookalike warning reads `Check this address`, `Its name uses an international form (xn--), which can look like another site's.`

Opened:

```
 🌐  Authenticate with MCP server linear
     mcp.linear.app · Opened, waiting for the agent to finish
                                     [Open again]  [Copy link]
```

Ended, one row with no buttons: the message, then the site and `Finished`, `Declined`, `Cancelled`, `No longer needed`, or, for `Unconfirmed`, `Opened`.

- Where it stands, the collapse of its step group, `Waiting for an answer`, the prompt input's words, and scrolling a focused control into view are a question's.
- Tab order: `Open link`, `Copy link`, `Cancel`, then the next stop. Escape goes to the prompt input and answers nothing. Nothing takes focus by itself.
- The opened row's buttons are keyboard stops too.
- The notification is a question's: ` needs an answer`, then the message's first line, and the site on the second line.

### 11. Versions

Client protocol 4 is **released**: `v0.4.0` ships it with `AGENT_REPLY` and `Entry::Question`. The main spec's "Transcript event forms are fixed for each protocol version" would then ask for protocol 5. The user decided on 2026-12-16, and again on 2026-12-18, to amend protocol 4 in place while there is one user (`archive/2026-12-19-agents-usage-antigravity/design.md:108`, `archive/2026-12-31-agents-permission-rules/design.md:10`). This change follows that decision, and marks no requirement as changed by it.

| Meeting | What happens |
|---|---|
| New Brindle, old core | The core refuses URL mode as today. No link entry ever comes |
| Old Brindle, new core | Brindle can't decode the new entry kind in a session that holds one. The same risk was taken by each earlier amendment. It ends by updating Brindle |
| New core, old checkpoint | `rpc.links` and `rpc.opened` are absent and read as empty |
| Old core, new checkpoint | Only a downgrade, which `process R12` doesn't do |

New fixtures in `transcript/tests/fixtures/v4/` and a client transcript pin the forms. No existing fixture changes (`process R4`–`R6`).

### 12. Restarts

- **Core restart (SIGKILL):** both maps are in the checkpoint beside `rpc.questions` (`acp/checkpoint/state.rs:966`), left out when empty. Adoption checks that the log's waiting and opened links are exactly the maps', and refuses a checkpoint that disagrees. A reply is checkpointed as a form's is, so the agent gets one answer.
- **Brindle crash:** the core holds everything. The replay shows the card or the row. A crash between the `OK` and the opener leaves an opened row, whose `Open again` opens the page.
- **Upgrade:** as a core restart. The holder keeps the agent's pipes, so a callback listener lives on.
- **The agent's exit:** decision 3's table.

### 13. `process R19`

Its text says that the core offers forms alone and refuses URL mode and request scope. The implementation changes that text in the same commit: a URL request waits for the attached client's `AGENT_REPLY` as a form does, and the core answers one on its own only in the cases of decision 3's table, or to decline an address that decision 5 refuses.

## Design system

The reference is the one `ui/README.md` pins.

| Part | Follows | Difference |
|---|---|---|
| The card | Card, https://ui.shadcn.com/docs/components/card | none; the question card's frame |
| Title and the line under it | Field (`FieldSet`, `FieldLegend`, `FieldDescription`), https://ui.shadcn.com/docs/components/field | none |
| The address | Code Block, https://ui.shadcn.com/docs/components/code-block | none: the site is its title, the address wraps, and it has no copy button, since the footer has one that the keyboard reaches |
| A warning | Alert, default variant, https://ui.shadcn.com/docs/components/alert | none; icon `TriangleAlert` |
| `Cancel`, `Copy link`, `Open link` | Button `ghost`, `outline`, `default`, in `CardFooter`, https://ui.shadcn.com/docs/components/button | none |
| The opened and ended rows | Item, https://ui.shadcn.com/docs/components/item | none; media icon `Globe`, the buttons in `ItemActions` as Button `outline` `sm` |

There is no gap to approve. The user approved the look (decision 10's drawing) on 2027-01-02.

## Risks / Trade-offs

- **[The adapters were read, not run]** → Task 1.1 takes captures before the decoder is written. If one disagrees, this design is changed first.
- **[A phishing page]** → The card shows the host and the whole address, and nothing opens without a press. Brindle can't judge the page.
- **[An MCP server on plain `http` in a private network can't be opened]** → The notice says why. Allowing it is one line in the parser.
- **[A long address may not open on Windows]** → The 8 KiB bound is Brindle's. What the Windows shell takes wasn't checked. Task 7.2 checks a 4 KiB address there; if it fails, the opener's notice shows, and `Copy link` works.
- **[The device code shows in the log and in a notification]** → It is good for one short login, and the person must read it somewhere.
- **[`redirect_uri` is missing or hidden in a pushed request]** → No warning shows, and the sign-in fails at its end on a remote.
- **[Codex's permission request for URLs goes away]** → It is replaced by the card, which shows more.

## Migration Plan

Nothing to migrate. To roll back, revert the change. A session that holds a link request can't then be adopted or shown, so end such sessions first.

## Answered by the user (2027-01-02)

1. **Remotes:** warn, and still open (decision 7).
2. **Addresses:** `https` anywhere, and `http` to this machine only (decision 5).
3. **Codex's device-code login:** take URL requests made for a login in progress (decision 8).
4. **The look:** decision 10's card and rows, as drawn.
