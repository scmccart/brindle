# Proposal

**Depends on:** `agents-plans`, archived: the plan's types, bounds, dismissal, checkpoint and drawing.
**Next:** `agents-brindle-instructions` tells agents to use their plan tool, and wants this to land first.

**Status: approved by the user, 2026-12-23.**

## Why

Antigravity sends no ACP plan. It keeps its steps with a tool call of its own, `update_steps` (`kind: "other"`, `title: "Run update_steps"`, `rawInput.steps: [{status, title}]` with the whole list, status `pending`, `in_progress` or `done`), and Brindle draws that as a tool row. The plan never appears above the prompt, where other agents' plans do. The captures (`antigravity-1.5.17-plan-multistep-advertised.log`, and a record of 1.5.32) show four lists, each sent twice, as `tool_call` and as `tool_call_update`. `agents-plans` decision 13 named this as a follow-up.

## What Changes

**The terminal server turns such a call into the session's plan**, through the path an ACP plan takes, so drawing, folding, dismissing, checkpoints and the dump come with it. The wire doesn't change: it is the existing plan event.

- **Recognised by structure, never by the title.** The agent is Antigravity (`agentInfo.name` is `Antigravity ACP Server`, which the checkpoint keeps), the call's own `name` is `update_steps`, and `rawInput.steps` is a list whose every item has a non-empty string `title` and a `status` of `pending`, `in_progress` or `done`. The decoder reads this (`ToolDetail.steps`); the reducer decides.
- **The plan is `antigravity-steps`**, a checklist the list replaces as a whole. `done` is completed, and every item's priority is medium. An empty list removes the plan, as an empty ACP plan does. The bounds are an ACP plan's (item count, text lengths, the session's plans limit), and the repeated call (same list) sends nothing.
- **Its rows are left out, but only when the plan took the call.** Anything that differs (an unknown status, a missing or empty title, no list, another name, a failed call, another agent) leaves an ordinary tool row, and the plan stays as it was. A call that already has a row, because a permission request for it came first, keeps it: the request shows as usual, the plan is set all the same, and the row goes on as any call's.
- **Which plan.** A subagent's call goes to the subagent's log, where its ACP plan would. 
- **An ACP plan wins.** While a log holds, or the session has dismissed, a plan the agent sent as ACP, its `update_steps` calls are ordinary rows; and an ACP plan that arrives while the steps plan is held removes the steps plan. Antigravity sends none today, so this only keeps the two from showing side by side.
- **A `session/load` replay** applies each list as a plan while its rows stay muted, so it ends with the last list and no rows.

## Impact

- `remote-agent/src/acp/{forms.rs, v1/decode.rs, reduce/plans.rs, reduce/mod.rs, reduce/children.rs}`.
- No wire, checkpoint or config change: the plan and the agent's name are already in the checkpoint.
- `PLAN_CAPTURES` pins the capture's four lists and no row; the `BEFORE_AIR` snapshot of that capture is retired, since its events changed on purpose.
