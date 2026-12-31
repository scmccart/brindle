## Why

Two notices say again what the person can already see or knows. With secrets locked, a waiting zone's cover offers Unlock and a banner under the tab strip offers it a second time. After `/clear`, the notice line says the earlier conversation is under Agent Conversations…, which the person who typed `/clear` doesn't need to be told.

## What Changes

- The window's secrets warning shows only when the platform has no secret store, where programs start without their secrets and no zone waits. It has no action.
- No warning shows while a start waits behind a cover: secrets locked, or a store unavailable for a reason that can pass.
- A failed unlock's cause, which only the warning said, is said by the waiting cover as part of why secrets are locked. A dismissed unlock adds nothing, as before. With no zone waiting, the active window's notice line says it once.
- `/clear` shows no notice. The conversation stays in the agent's list, and the tab's manual title still goes.
- The `unlock-secrets` pointer name, and the `unlock=` of the `--- secrets` dump line, are gone.
- Unlock Secrets in the command palette, the cover's Unlock and Check again, and the Secrets section in Settings are unchanged.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `secrets`: what the window warns of, where Unlock is offered, and what the waiting cover says.
- `agent-zones`: no notice after `/clear`.

## Impact

`src/secrets/` (lock, plan, notices, entity), `src/workspace.rs`, `src/agent/` (the app's `Cleared` loses `listed`; the transcript event and the wire keep it), `src/pointer_hook.rs`, the e2e cases for secrets and clearing, and the README and docs.
