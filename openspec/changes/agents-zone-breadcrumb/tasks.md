# Tasks

## 0. Gate

- [ ] 0.1 The user answers gap G23 (the header row, design decision 3); record the answer in design.md's Design system table, and take the fallback in "Risks" if refused. Nothing in groups 2–3 is built before this.

## 1. The Breadcrumb component (`brindle-ui`, shadcn Breadcrumb)

- [ ] 1.1 Add `Icon::Ellipsis` (Lucide `ellipsis`, the reference's `MoreHorizontalIcon`) beside `ChevronRight` in `ui/src/icon.rs`, with its SVG; verify `cargo test -p brindle-ui icon` passes.
- [ ] 1.2 Add `ui/src/components/breadcrumb.rs` (`//! Follows: https://ui.shadcn.com/docs/components/breadcrumb`): `Breadcrumb` (`RenderOnce`) over `BreadcrumbItem::{Page, Link, Ellipsis}` (a closed enum, `design R8`), with the Vega classes of design decision 2, a `chevron-right` `size-3.5` separator between each pair, a link's press asking the owner and taking no focus, and debug selectors `breadcrumb-item-N` and `breadcrumb-separator-N`; export it from `ui/src/components/mod.rs`. Verify with a GPUI test-window test that a page-only trail draws one item and no separator, a three-item trail draws two separators, and a link press reaches its callback without moving focus.
- [ ] 1.3 Add a gallery entry (a one-item trail, a link › page trail, and one with an ellipsis) and list `Breadcrumb` in `ui/README.md`'s components with its constraints (design table: `gap-1.5` at every width, separators placed by the list, a press with no `href`); verify `cargo test -p brindle --test architecture` (`ui_components_name_their_counterpart`, `brindle_additions_are_listed`) passes. The gallery check (`-- --check`) opens a window: ask the user first (`testing R5`).

## 2. The header row and the move (gap G23, once approved)

- [ ] 2.1 Add `ChatInset::Header` (`px-3 pt-2`, a row: `flex items-center justify-between min-w-0`) to `ui/src/primitives/chat.rs`, and list G23 in `ui/README.md`'s deviations with this change's name; verify `cargo test -p brindle-ui` passes.
- [ ] 2.2 Remove `Place`/`PromptPlace`, `set_place`, `place()` and the `prompt-place` addon from `ui/src/components/prompt_input.rs` and `ui/README.md`'s prompt input entry; verify `cargo build --workspace` and `cargo test -p brindle-ui` pass.
- [ ] 2.3 In `src/agent/view.rs`, turn `place_of` into `crumb_root_of` (label and full path, unchanged text rules), keep the last value on `AgentView` in `refresh`, and draw `ChatInset::Header` holding a `Breadcrumb` of one `BreadcrumbItem::Page` wrapped in a Tooltip of the full path, as the first child of the zone's column above the banner (design decisions 3–4); the view sets no styling (`design R5`).
- [ ] 2.4 Rewrite `the_prompt_says_where_the_session_works_and_the_dump_carries_the_full_path` in `src/agent/view/tests.rs` as a view test of the spec's "A local directory" and "The only item" scenarios: the crumb reads `~/src/api`, its tooltip value is the full path, `breadcrumb-separator-0` is absent, `prompt-place-text` is absent, the header's bounds sit above `agent-banner`'s when a banner shows, and the dump's `--- agent` line still carries `cwd="…"`. Add a view test that the header's bounds don't move after `ScrollPageUp` ("A long conversation"), and one that the crumb shows while the agent is still starting ("Shown while starting"). Verify `cargo test -p brindle agent::view` passes.

## 3. Documents and the plan that builds on this

- [ ] 3.1 Update `docs/code-map.md`: the prompt input's bottom addon (no place), the agent zone's layout (the header row and its Breadcrumb), and `directory_label`'s use as the crumb; verify by reading the entries against the code.
- [ ] 3.2 Edit `openspec/changes/agents-air-background-work/proposal.md`'s breadcrumb bullet: the trail's first item is the directory (this change), it always shows, and it becomes a link back once a child is open; verify `openspec validate agents-air-background-work` passes.
- [ ] 3.3 Run `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo test --workspace`; both pass.
- [ ] 3.4 Manual check (real pointer): the crumb's tooltip appears on hover with the full path, and a narrow zone wraps the trail without clipping; add it to `docs/manual-checks/README.md` and hand it to the user with `scripts/run-throwaway.ps1`.

## Workflow follow-up

- Archive the change after review, then verify `openspec/specs/agent-zones/spec.md` carries the modified requirement.
