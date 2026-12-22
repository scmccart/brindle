# Proposal

**Depends on:** `ui-sidebar` (the Sidebar and Collapsible the gallery composes).

## Why

The `brindle-ui` gallery (`ui/examples/gallery.rs`, about 7,250 lines in one file) is one long page holding every component. Finding one component means scrolling through all of them. `ui-sidebar` adds a full Sidebar, and the next changes add more components, so the page only grows. The gallery should be organised as shadcn's docs are: a sidebar of components, each on its own page.

## What Changes

- The gallery window composes a `brindle-ui` Sidebar. Its groups follow the pinned reference's docs:
  - "Components": shadcn components, alphabetical, as ui.shadcn.com lists them;
  - "AI Elements": as the AI Elements docs list them;
  - "Brindle": components with no counterpart: `Choice Preview`, the icons, `Table` (G30) and the theme scopes.

  Each item opens one component's page in the inset. The inset header holds the trigger and a breadcrumb (`Group › Component`). The dark-mode toggle moves to the sidebar's footer.
- Each page shows its component in every variant, size and state, as the long page does today. Every component whose module follows a docs page of its own has a page of its own, so Badge, Hover Card, Input Group, Message, Message Scroller, Skeleton, Textarea, Trace, Prompt Input and Suggestion are no longer shown only inside another page. Nothing the gallery shows is dropped, only moved.
- The gallery demonstrates the Sidebar with itself: collapsible groups, the active item, collapse to icons, the rail, the narrow-window sheet, and Toggle Sidebar (ctrl-shift-b). Its "Sidebar" page shows the variants (`sidebar`, `floating`, `inset`) and both sides in a frame.
- The example splits into modules: one per page, its demo state beside it, and the checker in its own module. Each page module holds its page's checks.
- `--check` opens each check's page (through the sidebar's own action, as a person would) before driving its scenario. Its output stays one `ok`, `FAIL` or `SKIP` line per check, so existing check names are kept. A new check walks every page and fails on a page that panics or draws nothing.
- `--page NAME` opens the gallery on a page, so working on one component starts there.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. The gallery is a development tool; the `ui-components` scenarios it drives don't change. `.openspec.yaml` sets `skip_specs: true`.

## Impact

- `ui/examples/gallery.rs` becomes `ui/examples/gallery/main.rs` with page modules (`ui/examples/gallery/pages/*.rs`), `state.rs`, and `check.rs`.
- `ui/README.md` ("Gallery"): the layout, `--page`, and how a check names its page.
- `.agents/rules/ui.md` and `docs/code-map.md` (the `brindle-ui` entry), where they describe the gallery.
- CI's gallery `--check` job, if its invocation or path changes.
