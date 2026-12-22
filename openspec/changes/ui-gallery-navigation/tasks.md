# Tasks

## 1. The catalogue

- [ ] 1.1 Add `Page`, `Group` and `catalogue()` with `title`, `slug` and `docs_url` (design 1). Add unit tests: every page appears once, slugs are unique, and every exported component has a page. Verify with `cargo test -p brindle-ui --example gallery`.

## 2. Split the example (a move, no behaviour change)

- [x] 2.1 Move `ui/examples/gallery.rs` to `ui/examples/gallery/main.rs`, the demo state to `state.rs`, and the checker to `check.rs` (design 3), with no edits beyond paths. Verify with `cargo clippy -p brindle-ui --all-targets -- -D warnings`.
- [ ] 2.2 Move each section into `pages/<slug>.rs`, each with its `render` and its checks, bodies unchanged, still drawn on one long page in catalogue order. A demo that a check uses across sections goes to the page of the component it checks. Verify that `scripts/with-xvfb cargo run -p brindle-ui --example gallery -- --check` prints the same `ok` and `SKIP` names as before the move (diff the two outputs).

## 3. Navigation

- [ ] 3.1 Compose the Sidebar layout of design 2 (collapsible groups through `Collapsible`, icon collapse, rail, inset header with trigger and breadcrumb, dark toggle in the footer, ctrl-shift-b), drawing only the selected page. Verify with `TestAppContext` layout tests: choosing an item shows its page and breadcrumb, and a group collapses.
- [ ] 3.2 Register each check with its page and open the page before it runs, and add `every-page-draws` and `sidebar-item-opens-its-page` (design 4). Verify that the `--check` output has the same names as task 2.2's plus the two new ones, all `ok` or the same `SKIP`s, under `scripts/with-xvfb`.
- [ ] 3.3 Add `--page NAME` (design 5), with a unit test for slug parsing and the usage error. Verify with `scripts/with-xvfb cargo run -p brindle-ui --example gallery -- --check --page button`, which runs only Button's checks.
- [ ] 3.4 Add the Sidebar page: the three variants and both sides in frames, a menu with badges, actions, a sub-menu and skeletons, and SidebarInput. Verify with a gallery check that the frames draw.

## 4. Docs and integration

- [ ] 4.1 Rewrite `ui/README.md`'s "Gallery" section for the layout, `--page` and how a check names its page, and update `docs/code-map.md`'s `brindle-ui` entry and `.agents/rules/ui.md`. Verify that the README's commands run as written under `scripts/with-xvfb`.
- [ ] 4.2 Ask the brindle-windows session to run `--check` on Windows, where the pointer checks run; verify that every check is `ok`.
- [ ] 4.3 Add a manual check to `docs/manual-checks/README.md`: browse the gallery with the pointer and keys, collapse to icons, narrow the window to get the sheet, and use ctrl-shift-b. Verify that the entry names its steps and expected results.

## Workflow follow-up

- Archive the change on the implementation PR (no specs to sync).
