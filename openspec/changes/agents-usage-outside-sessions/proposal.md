# Proposal

**Depends on:** `agents-usage-ledger`.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-13).** Split out of `agents-usage-ledger` by the user's decision 3 of 2026-12-13: the ledger counts only conversations Brindle started. It has no design, specs or tasks yet.

## Why

A person who also runs Claude Code, Codex or Copilot outside Brindle sees only part of their usage in the Usage section. The agents keep their own histories on disk (Claude's project transcripts, Codex's rollouts, Copilot's session state), so the server could count those conversations too.

## What Changes

- Behind an opt-in, the server would scan each agent's history on its host for conversations no session of it started, and count them in the ledger with the same rules (the agent's figures authoritative, each conversation once by its ACP session id), marked as found rather than started.
- The Usage section would show those totals apart from the conversations Brindle started, or say they are included.

## Open questions

1. The opt-in: per host, per profile or per agent, and where it is set.
2. When to scan (at the core's start, on a timer, when the section asks) and how far back, within which bounds.
3. Whether found conversations share rows with started ones or keep their own.
4. Reading files that hold whole conversations Brindle never saw: what the person is told before turning it on.

## Capabilities

### Modified Capabilities
- `agent-usage-ledger` (after `agents-usage-ledger` is archived), and `settings-dialog`'s Usage section.

## Impact

- `remote-agent/src/agent_files/` (walks of each agent's history), `remote-agent/src/usage/`, the core's workers, and the settings dialog. A config key for the opt-in.
