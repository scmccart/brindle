---
paths:
  - "ui/**"
trigger: glob
globs: "ui/**"
description: "Rules for brindle-ui: reusable GPUI components and tokens with no IO or app knowledge."
---
# brindle-ui: components and tokens on gpui alone

You are editing the shared UI crate. Read `docs/architecture/ports-and-adapters.md`, `docs/architecture/functional-core-imperative-shell.md` and `docs/architecture/design-system.md` before non-trivial changes, and `ui/README.md` for the component list and the listed differences from shadcn.

- Its dependencies are `gpui` and the `log` facade (a failed icon is logged once), plus `gpui_platform` as a dev-dependency for the gallery example, and the crate does no IO of its own (`ports R2`, `R3`).
- It knows nothing of terminals, config, `Settings`, terminal themes or the `ACTIONS` table. Components take tokens and plain values; the app maps its concepts onto them (`ports R2`).
- It binds no keys itself: `default_bindings()` returns them and the app chains them in (`ports R2`).
- State and rules go in a GPUI-free model (`EditState`, the filter, placement, list navigation) with unit tests; the entity adds focus, input and painting (`fcis R1`, `R5`).
- Keep choices by value, not by index, across a rebuild of the list (`types R3`).
- Follow the pinned reference (`design R1`): shadcn/ui at https://ui.shadcn.com/docs/components and its AI Elements at https://ui.shadcn.com/docs/ai-elements, source https://github.com/shadcn-ui/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style (`apps/v4/registry/styles/style-vega.css`). Read the component's source and style there, not on `main`.
- Each component's module doc starts `//! Follows:` and its counterpart's docs URL, or `//! Gap:` and the change that approved it (`design R6`).
- A difference is a constraint (naming the gpui fact or rule that forces it) or a gap the user approved (naming the change), listed in `ui/README.md`; any other is a defect (`design R2`–`R4`). A variant or part the counterpart lacks is a Brindle addition: `//! Brindle addition (Gn): …` in the component and a line in `ui/README.md`'s "Brindle additions" (`design R8`).
- An interactive component sets its counterpart's semantics through `a11y::Semantic` (`.semantics(..)`, `.on_assistive(..)`), takes a required name where a person can't read one, and keys item ids by value; only `ui/src/a11y.rs` calls gpui's `aria_*`, `on_a11y_action` or `Role` (`design R9`).
- Behaviour changes get a gallery check (`-- --check`); the gallery opens a window, so ask first (`testing R5`), or run it headless under `scripts/with-xvfb`, as CI's `test` job does with `BRINDLE_TEST_REQUIRE=gallery-pixels`. A check presses the pointer and releases keys by `Window::dispatch_event` and reads pixels (`c.pixels`) on Linux and Windows: none is Windows-only and none skips on a runner. It waits for frames (`c.tick()`, `c.until(..)`), never a sleep (`testing R9`). A new component gets a page in `ui/examples/gallery/` (`catalogue.rs`, `pages/<slug>.rs`), and each check is registered with its page in `registry.rs` (`ui/README.md`, "Gallery"); a unit test fails for a component on no page.

If a component needs to know about a terminal, a profile or a config key, that knowledge belongs in `src/`, passed in as a value or a callback the app supplies.

Enforced by: `tests/architecture.rs` (`crates_below_the_app_name_only_their_allowed_dependencies`, `brindle_ui_does_no_io_of_its_own`, `ui_components_name_their_counterpart`, `brindle_additions_are_listed`, `ui_components_set_semantics`, `aria_setters_stay_in_the_applier`).
