# Proposal

**Depends on:** `agents-air-codex` (Brindle declares Codex's AIR records but not `codexHooks`).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-11).** Recorded as `agents-air-codex`'s open question 1 recommends: hook trust stays out of that change, and this follow-up decides whether Brindle offers it. It has no design, specs or tasks yet.

## Why

codex-acp's AIR extensions (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md, experimental) add `codexHooks`: a client that declares it can list a project's hooks (`_codex/hooks/list`) and trust one (`_codex/hooks/trust`). Codex runs only trusted hooks, so a project's startup hooks may not run in a Brindle session until the user trusts them with the Codex CLI. Trust is written to `hooks.state` in `$CODEX_HOME/config.toml`, for every project that uses that home, so a trust given in Brindle would change what the Codex CLI runs elsewhere too.

## What Changes (to design)

- Whether Brindle declares `codexHooks` at all, given that trust is global to the Codex home.
- If it does: where a project's untrusted hooks show (the zone's starting state, before a session opens, or a sheet), what a person sees of each hook (its command, its source), and how a trust is confirmed, saying that it applies to every project using that Codex home.
- How a refused or failed trust reads (`railway R8`), and what the dump prints.

## Open questions

- Is listing the hooks without offering trust worth having (the person then trusts them with the Codex CLI)?
- Does a remote session's Codex home, on another machine, change the answer?

## Licensing

As for `agents-air-codex`: the doc is Apache-2.0 and sets no terms of its own. Specs paraphrase and link it, and never copy its text.
