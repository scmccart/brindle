# Proposal

**Depends on:** `ui-accessibility` (dialogs named through the `a11y` primitive), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `ui-accessibility` recorded the missing component as a gap (its design's component table, the Dialog row). (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

Brindle's confirmations (closing a working agent, opening a link) are built from `brindle-ui`'s `Dialog`, so a screen reader announces them as ordinary dialogs. shadcn/ui, the design system's reference (`design R1`), has a separate AlertDialog for exactly this: a modal that interrupts the user with something they must answer, whose Radix primitive takes the `alertdialog` role, focuses the least destructive action, and doesn't close on a press outside. Without it the confirmations follow the reference only in look, and their role is wrong.

## What Changes

- `brindle-ui` gains `AlertDialog`, following shadcn's Alert Dialog: title, description, a footer of Cancel and an action, the `alertdialog` role, Cancel focused on open, escape cancelling, and no close on a backdrop press.
- The close confirmation and the link confirmation use it.
- The gallery shows it, and `ui/README.md` lists it.

## Open questions, to answer before a design

1. **Its relation to `Dialog`:** a variant of the same chrome, or a component of its own with the shared parts factored out.
2. **The backdrop:** today a press on the backdrop cancels a confirmation; Radix's AlertDialog ignores it. Whether Brindle follows the reference here, a behaviour change the user decides.
3. **The action's look:** shadcn's default action is the primary button; Brindle's close confirmation uses a destructive one.
4. **Modality:** gpui 0.3.0 has no `aria-modal` setter, so the role alone tells the screen reader; whether that is enough on Orca and Narrator.
