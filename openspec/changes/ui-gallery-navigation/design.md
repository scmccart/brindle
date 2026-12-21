# Design

## Context

`ui/examples/gallery.rs` is one `Gallery` view that renders every component on one scrolling page, with its demo state (tab lists, dialogs, menus, the conversation) held on `Gallery`. Its `check` module (`Checker::run`) waits for the first frames, then drives about 120 checks against elements that are all on screen at once: by recorded bounds, by focus handles, by dispatched keystrokes, and on Windows by messages posted to its own window. Nothing in CI runs it. It opens a window, so it is run by hand, or headless under `scripts/with-xvfb`. See proposal.md for why it changes.

## Goals / Non-Goals

**Goals:**
- One page per component, reached from a Sidebar grouped as the pinned reference's docs.
- Every check that passes today passes after the change, under the same name.
- The gallery doubles as the Sidebar's and Collapsible's showcase.

**Non-Goals:**
- No new component and no change to a component's behaviour. Pages only move what exists.
- No CI job for `--check` (it could follow under `scripts/with-xvfb`, but this change doesn't add one).
- No search box (the Sidebar's `SidebarInput` could hold one later).

## Decisions

### 1. Pages are a closed enum with a pure catalogue

`enum Page { Accordion, Alert, …, Sidebar, …, Conversation, …, Table, TextInput }` holds one variant per component page. `fn catalogue() -> &'static [(Group, &'static [Page])]` gives the sidebar's groups in order: `Group::{Components, AiElements, Brindle}`. Pages within a group are alphabetical by their docs title, except AI Elements, which keep the order of the AI Elements docs. `Page::title()`, `Page::slug()` (for `--page`) and `Page::docs_url()` are pure, and unit tests check that every page appears once and that slugs are unique. A component file in `ui/src/components/` that no page shows fails a unit test, which reads the module list from `ui/src/components/mod.rs` through `include_str!`, less modules the test lists as parts of another page, so a new component can't be left out of the gallery.

### 2. The window is a Sidebar over the page

`Gallery` holds `page: Page`, the `SidebarState`, and each group's Collapsible open state, all open by default. The layout:
- `SidebarProvider`;
- `Sidebar` (`collapsible = icon`, so the gallery shows collapse to icons; each item has an icon);
- `SidebarHeader`, holding the gallery's name;
- `SidebarContent`, holding one Collapsible `SidebarGroup` per group;
- `SidebarFooter`, holding the dark toggle;
- `SidebarRail`;
- `SidebarInset`, with `SidebarInsetHeader` (trigger, separator, breadcrumb `Group › Page`) and `SidebarInsetContent` (the page).

Toggle Sidebar (ctrl-shift-b) is bound as the app binds it. The demo state stays on `Gallery` (moved to `state.rs`), so a page keeps its state when the person leaves and comes back.

### 3. One module per page

`ui/examples/gallery/main.rs` declares `pages/mod.rs`, which has one `pages/<slug>.rs` per page. Each exposes `fn render(gallery: &Gallery, window, cx) -> AnyElement` and `fn checks() -> &'static [CheckFn]`. The page bodies are today's sections moved unchanged, so the move is reviewable as a move. Cargo builds a directory example from `examples/gallery/main.rs` with no manifest change, so `cargo run -p brindle-ui --example gallery` stays the command.

### 4. A check opens its page first

Each check is registered with its page: `Check { name, page, run }`. Before it runs, the checker dispatches the gallery's `OpenPage(page)` action, the one a sidebar item's press dispatches, waits a tick, and goes on as now. Check names don't change. One new check, `every-page-draws`, opens each page in catalogue order and fails on a panic or a page whose inset content has no child. A second new check, `sidebar-item-opens-its-page`, presses one item through the pointer path (on Windows) and checks the page and the breadcrumb.

### 5. `--page NAME`

It opens the gallery on the page whose slug is NAME. An unknown NAME prints the slugs and exits with status 2, a usage error. With `--check`, `--page` runs only that page's checks.

### Design system

| Part | Follows (pinned reference) | Differences |
|---|---|---|
| Gallery navigation | `Sidebar` with collapsible groups, as the docs' "Collapsible SidebarGroup" example and the `sidebar-01` block, https://ui.shadcn.com/docs/components/sidebar | none beyond `ui-sidebar`'s approved gaps |
| Group open state | `Collapsible`, https://ui.shadcn.com/docs/components/collapsible | none |
| Inset header breadcrumb | `Breadcrumb`, https://ui.shadcn.com/docs/components/breadcrumb, `Group › Page` as `sidebar-01` | none (the group is a page above the component, unlike settings' G-SB4) |
| Dark toggle in the footer | `Switch` with a label in `SidebarFooter`, https://ui.shadcn.com/docs/components/switch | none |

## Risks / Trade-offs

- **[A check that relied on two sections being on screen together]** A few checks may reach across sections (a popover's placement near another control). → Each page holds what its checks need, so such a demo moves whole onto the page of the component it checks. The move is listed in tasks 2.x.
- **[The move is large]** About 7,000 lines change place. → Section bodies move unchanged, in a commit of their own before the navigation commit, so review can diff the move apart from the new code.
- **[A page left empty by mistake]** → `every-page-draws`, and the unit test that every component has a page.

## Open Questions

None.
