# Proposal

**Depends on:** `agents-directory-picker` (archived 2026-12-06), whose decision 16 put the zone's directory in the prompt input's bottom row.
**Next:** `agents-air-background-work` builds its subagent trail on the breadcrumb this change adds: the directory becomes the trail's first item, where that proposal had `Main`.

**Asked by the user (dogfooding, 2026-12-08):** move the working directory to the top left of the agent zone, as the root of the breadcrumb trail planned for agent background work.

## Why

The directory sits at the end of the prompt input's bottom row, muted, between the reason and the Context trigger, where it competes with them for width and reads as a footnote. `agents-air-background-work` plans a Breadcrumb above the conversation for subagents (`Main › code-reviewer`). Putting the directory there now, as the trail's first item, gives it a fixed and prominent place and gives the later trail its root, so that change only adds items.

## What Changes

- An agent zone gains a header row at its top, above the banner, the notes and the conversation, holding a Breadcrumb (shadcn Breadcrumb). Its one item today is the zone's directory, as the current page, labelled as `directory_label` writes it (`~`, `…/` past 40 characters, the host first), with the full path in its tooltip. It shows in every phase from the first frame, as the label does today.
- The prompt input's bottom row no longer shows the directory: `PromptInput`'s place (`Place`, `set_place`) is removed.
- `brindle-ui` gains a `Breadcrumb` component following shadcn's (list, item, link, page, separator, ellipsis), with a gallery entry. This change uses only the list, one item and the page; the link, separator and ellipsis are built and tested for the trail to come.
- The header row itself has no shadcn counterpart: it is a gap for the user to approve (design, G23).
- The dump's `--- agent` line keeps `cwd="…"`; the header adds no dump line, since the trail holds nothing more until `agents-air-background-work`.

## Capabilities

### New Capabilities
- (none)

### Modified Capabilities
- `agent-zones`: "An agent zone shows its directory" moves the label from the prompt input's bottom row to the first item of a breadcrumb at the zone's top left.

## Impact

- `ui/src/components/breadcrumb.rs` (new), `ui/src/components/mod.rs`, `ui/src/components/prompt_input.rs` (the place removed), `ui/src/primitives/chat.rs` (a `ChatInset::Header`), `ui/README.md` (component list and the gap), `ui/examples/gallery.rs`.
- `src/agent/view.rs` (`place_of` becomes the breadcrumb's root; the header row in `render`), `src/agent/view/tests.rs`.
- `docs/code-map.md` (the agent zone's layout), `openspec/changes/agents-air-background-work/proposal.md` (the trail's first item is the directory).
- No wire, config or state file change.
