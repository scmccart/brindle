# Proposal

**Depends on:** `agents-quota-status` (the quota model, `QUOTA_READ`, the displays) and `agents-usage-antigravity` (the reader floor, `QUOTA_READ`'s `session` and `readers`, a failure on a profile, the zone's ask when shown). The two readers share everything but what they run and parse, including `agents-git-status`'s child-process places (`ChildPlaces`) and its process-tree kill.
**Next:** if Copilot adopts ACP's quota channel, `agents-quota-status` reads it with no change here, and this reader becomes its fallback.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D9.4 and D9.6 of the feedback batch are the design: start Copilot's own CLI in its documented server mode on the agent's host with a random connection token per read, `connect`, ask `account.getQuota`, stop it; reject GitHub's undocumented `copilot_internal/user` with stored tokens (as `agents-usage-copilot` decision 9 did); a billing API with a personal token only if the user wants it later. The live capture (JOB C, branch `capture/feedback-batch-20261217` at 79e6c920, `quota/copilot-headless-getquota.json` and `scripts/capture-copilot-headless-quota.py`) settled the protocol, so nothing is left to capture.

## Why

The user needs usage-window percentages for every agent. Copilot sends no quota over ACP and keeps none on disk (its event log holds spend, not entitlement); `/usage` prints only the session's AI credits. Its CLI's server mode, the route GitHub documents for the Copilot SDK (https://docs.github.com/en/copilot/how-tos/copilot-sdk/features/usage-and-billing), answers `account.getQuota` with the account's monthly entitlements, using Copilot's own login, with no session and no premium request.

## What Changes

- The terminal server on the agent's host starts the Copilot profile's own program as `copilot --headless --port 0`, with the profile's environment and a fresh random `COPILOT_CONNECTION_TOKEN`, reads the port it listens on, connects to it on the loopback address only, sends `connect` with the token and then `account.getQuota`, and stops the program and everything it started. The token is never logged, shown or kept.
- The answer's snapshots (premium requests, chat, completions) become pools of the quota model: the share used (100% less what remains), the requests used of the entitlement, the monthly reset; an unlimited entitlement reads as unlimited; an account with no quota for a kind (token-based billing) shows that pool as unavailable.
- It reads on the same terms as Antigravity's reader: when Settings › Usage asks (each Copilot profile on the host, running or not) and when a shown Copilot zone asks, at most once a minute per host and profile.
- Every way a read fails is a closed outcome (the program not found, no port announced, the token refused, an error answer, too slow, an answer it can't read), shown on the profile in Settings › Usage.
- A pure codec for the server's `Content-Length` framing and a pure decoder of its answers, pinned by fixtures from the capture.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the server reads Copilot's limits from its own CLI's server mode, privately, bounded, each failure an outcome.
- `agent-zones`: a Copilot zone shows its monthly entitlements and asks for a read when shown.
- `agent-usage-ledger`: a fresh read reaches the named Copilot profiles.
- `settings-dialog`: the Usage section reads each Copilot profile's limits, with requests used of the entitlement.

## Impact

- `brindle-transcript`: nothing; `QuotaSource::CopilotCli` is declared by `agents-quota-status`.
- `brindle-remote-agent`: `usage/copilot_quota.rs` (pure: `reader_of`, the framing codec, the requests, the answer's decoder, the outcome); a seam item starting a reader program in its own process group or job and killing it whole; the reader worker on `agents-git-status`'s child-process places (`ChildPlaces`, through `agents-usage-antigravity`); `process R8`'s child-process sentence gains its bounds.
- `brindle`: Copilot pools' scope and names in `src/agent/model/quota.rs`; the Usage section names Copilot profiles.
- No new dependency (`ports R3`): the framing is hand-written, the socket is `std::net`, the token comes from the platform's existing `random_u64`.
- Docs: `docs/architecture/process-architecture.md` (`process R8`), `docs/code-map.md`, `docs/manual-checks/README.md`.
