# Tasks

## 1. The Breadcrumb component (`brindle-ui`, shadcn Breadcrumb)

- [x] 1.1 Add `Icon::Ellipsis` (Lucide `ellipsis`, the reference's `MoreHorizontalIcon`) beside `ChevronRight` in `ui/src/icon.rs`, with its SVG; verify `cargo test -p brindle-ui icon` passes.
- [x] 1.2 Add `ui/src/components/breadcrumb.rs` (`//! Follows: https://ui.shadcn.com/docs/components/breadcrumb`): `Breadcrumb` (`RenderOnce`) over `BreadcrumbItem::{Page, Link, Ellipsis}` (a closed enum, `design R8`), with the Vega classes of design decision 2, a `chevron-right` `size-3.5` separator between each pair, a link's press asking the owner and taking no focus, and debug selectors `breadcrumb-item-N` and `breadcrumb-separator-N`; export it from `ui/src/components/mod.rs`. Verify with a GPUI test-window test that a page-only trail draws one item and no separator, a three-item trail draws two separators, and a link press reaches its callback without moving focus.
- [x] 1.3 Add a gallery entry (a one-item trail, a link › page trail, and one with an ellipsis) and list `Breadcrumb` in `ui/README.md`'s components with its constraints (design table: `gap-1.5` at every width, separators placed by the list, a press with no `href`); verify `cargo test -p brindle --test architecture` (`ui_components_name_their_counterpart`, `brindle_additions_are_listed`) passes. The gallery check (`-- --check`) opens a window: ask the user first (`testing R5`).

## 2. The dock row and the move (gap G23, approved 2026-12-08)

- [x] 2.1 List G23 (the dock row above the prompt input, approved by the user on 2026-12-08) in `ui/README.md`'s deviations with this change's name; verify `cargo test -p brindle --test architecture` passes.
- [x] 2.2 Remove `Place`/`PromptPlace`, `set_place`, `place()` and the `prompt-place` addon from `ui/src/components/prompt_input.rs` and `ui/README.md`'s prompt input entry; verify `cargo build --workspace` and `cargo test -p brindle-ui` pass.
- [x] 2.3 In `src/agent/view.rs`, turn `place_of` into `crumb_root_of` (label and full path, unchanged text rules), keep the last value on `AgentView` in `refresh`, and add to the dock, between the suggestion and the prompt's drop frame, a row (`flex items-center justify-between min-w-0`, debug selector `agent-trail`) holding a `Breadcrumb` of one `BreadcrumbItem::Page` wrapped in a Tooltip of the full path, its end empty (design decision 3); the view sets no colours, sizes or padding (`design R5`).
- [x] 2.4 Rewrite `the_prompt_says_where_the_session_works_and_the_dump_carries_the_full_path` in `src/agent/view/tests.rs` as a view test of "A local directory" and "The only item": the crumb reads `~/src/api`, its tooltip value is the full path, `breadcrumb-separator-0` and `prompt-place-text` are absent, `agent-trail`'s bounds end above `agent-prompt-drop`'s top, and the dump's `--- agent` line still carries `cwd="…"`. Add view tests for "Below a suggestion" (`agent-trail` between the suggestion's bounds and the prompt's), "Shown while starting", "A long conversation" (`agent-trail`'s bounds unchanged after `ScrollPageUp`) and "Narrowed while following the end" (narrow the test window until the label no longer fits: `agent-trail` stays one line, the crumb ends inside it, and the last item's bounds end above the dock's top; reworded for decision 2's truncation, user 2026-12-09). Verify `cargo test -p brindle agent::view` passes.
- [x] 2.5 Truncate each item's text (`min-w-0 truncate`, design decision 2's deviation, chosen by the user 2026-12-09) in `ui/src/components/breadcrumb.rs` and list it in `ui/README.md`'s Breadcrumb deviations; replace the gallery's box-only `breadcrumbs-short-trails-one-line` with `text-paints-inside-its-box`, which reads painted pixels; verify it fails on the wrapping items and passes after.

## 3. Documents and the plan that builds on this

- [x] 3.1 Update `docs/code-map.md`: the prompt input's bottom addon (no place), the agent zone's layout (the header row and its Breadcrumb), and `directory_label`'s use as the crumb; verify by reading the entries against the code.
- [x] 3.2 Edit `openspec/changes/agents-air-background-work/proposal.md`'s breadcrumb bullet: the trail's first item is the directory (this change), it always shows, and it becomes a link back once a child is open; verify `openspec validate agents-air-background-work` reports only the proposal stage's missing deltas.
- [x] 3.3 Run `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo test --workspace`; both pass.
- [x] 3.4 Manual check (real pointer): the crumb's tooltip appears on hover with the full path, and dragging a split to narrow the zone truncates the crumb with an ellipsis on its one line while the conversation keeps its end; add it to `docs/manual-checks/README.md` and hand it to the user with `scripts/run-throwaway.ps1`.

## Workflow follow-up

- Archive the change after review, then verify `openspec/specs/agent-zones/spec.md` carries the modified requirement.
