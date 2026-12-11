# Proposal

**Depends on:** `agents-directory-picker` (archived 2026-12-06), whose decision 16 put the zone's directory in the prompt input's bottom row.
**Next:** `agents-air-background-work` builds its subagent trail on the breadcrumb this change adds: the directory becomes the trail's first item, where that proposal had `Main`.

**Asked by the user (dogfooding, 2026-12-08):** move the working directory to the top left of the agent zone, as the root of the breadcrumb trail planned for agent background work.

**Decided (user, 2026-12-08), after the first draft:** on reflection the user wants this context near the prompt input, not at the zone's top. The breadcrumb gets a slot of its own in the dock, directly above the prompt input, always present (the gap G23 this needs is approved). The directory replaces `Main` as the trail's first item, and the row always shows.

## Why

The directory sits at the end of the prompt input's bottom row, muted, between the reason and the Context trigger, where it competes with them for width and reads as a footnote. `agents-air-background-work` plans a Breadcrumb above the conversation for subagents (`Main › code-reviewer`). Putting the directory in a breadcrumb of its own now, as the trail's first item, gives it a fixed and readable place beside the prompt, where the user looks while writing, and gives the later trail its root, so that change only adds items.

## What Changes

- An agent zone's dock gains a row directly above the prompt input, under the plans, the alert, the login row and the suggestion, holding a Breadcrumb (shadcn Breadcrumb). The row's end stays free for `agents-air-background-work`'s children dropdown. Its one item today is the zone's directory, as the current page, labelled as `directory_label` writes it (`~`, `…/` past 40 characters, the host first), with the full path in its tooltip. It shows in every phase from the first frame, as the label does today.
- The prompt input's bottom row no longer shows the directory: `PromptInput`'s place (`Place`, `set_place`) is removed.
- `brindle-ui` gains a `Breadcrumb` component following shadcn's (list, item, link, page, separator, ellipsis), with a gallery entry. This change uses only the list, one item and the page; the link, separator and ellipsis are built and tested for the trail to come.
- The row itself has no shadcn counterpart: gap G23, approved by the user on 2026-12-08.
- The dump's `--- agent` line keeps `cwd="…"`; the row adds no dump line, since the trail holds nothing more until `agents-air-background-work`.

## Capabilities

### New Capabilities
- (none)

### Modified Capabilities
- `agent-zones`: "An agent zone shows its directory" moves the label from the prompt input's bottom row to the first item of a breadcrumb in the row directly above the prompt input.

## Impact

- `ui/src/components/breadcrumb.rs` (new), `ui/src/components/mod.rs`, `ui/src/components/prompt_input.rs` (the place removed), `ui/README.md` (component list and the gap), `ui/examples/gallery.rs`.
- `src/agent/view.rs` (`place_of` becomes the breadcrumb's root; the row in the dock in `render`), `src/agent/view/tests.rs`.
- `docs/code-map.md` (the agent zone's layout), `openspec/changes/agents-air-background-work/proposal.md` (the trail's first item is the directory).
- No wire, config or state file change.
