# Design system

Everything a person sees in Brindle follows one pinned reference: shadcn/ui and its AI Elements patterns, at a named commit, in one base and one style. This governs `brindle-ui` (`ui/**`) and the views in the app crate that compose it, and every design that adds or changes UI.

## Why

The agent screens drifted from shadcn/ui one change at a time (OpenSpec change `agents-ui-ai-elements`, design.md, "Why the agent screens drifted"). No reference was pinned, so each designer took it from wherever they found it and nobody could check a component against it. Listing a difference in `ui/README.md` made it legal, so each change grew the nearest component with a one-off setter and wrote the difference down. Designs named the crate boundary (`ports R2`) where they should have named the counterpart. Implementers' flags that left the reference were built "as recommended" without an answer. And `src/agent/view.rs` set its own colours, sizes and borders on a dozen parts, because nothing stopped it.

## The idea

- One reference, pinned: the docs, the source at a commit, the base (Radix) and the style (Vega). A component names its counterpart; a part with no counterpart is a gap the user answers before it is built.
- A difference is a constraint (a gpui fact or a repo rule forces it), an approved gap (the user chose it, in a named change), or a defect.
- Views compose; components style. An app view sets no colour, size, border, radius, opacity, padding or font: it builds `brindle-ui` components from its model's values.

## The reference

- **Patterns:** https://ui.shadcn.com/docs/ai-elements (the Radix pages, `/docs/ai-elements/radix/<pattern>`).
- **Components:** https://ui.shadcn.com/docs/components.
- **Source:** https://github.com/shadcn-ui/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`: anatomy and props from `apps/v4/registry/bases/radix/ui/`, compositions from `apps/v4/examples/radix/`, sizes and colours from `apps/v4/registry/styles/style-vega.css`.
- **Base:** Radix. **Style:** Vega.

`ui/README.md`'s "Reference" repeats this; the two change together.

## Rules

- **R1.** Every part a person sees MUST follow a named shadcn/ui component or AI Elements pattern at the pinned reference, in anatomy, sizes, variants and states.
- **R2.** A design that adds or changes UI MUST carry a "Design system" table: each part, the component or pattern it follows by name and docs URL, and every difference with its kind (constraint, approved gap, gap to approve).
- **R3.** A part with no counterpart is a gap: the design proposes a solution built from shadcn/ui components, and it is not built until the user approves it. An implementer's flag that departs from the reference waits for the user's answer; it is never "taken as recommended".
- **R4.** A constraint MUST name the gpui fact or repo rule that forces it, and MUST be the least deviation that meets it.
- **R5.** App views MUST compose `brindle-ui` components and set no colours, text sizes, borders, radii, opacity, padding or fonts.
- **R6.** Each `brindle-ui` component's module doc MUST start with `Follows:` and its counterpart's docs URL, or `Gap:` and the change that approved it.
- **R7.** The pin MUST move only in a change of its own, which re-runs the audit.
- **R8.** A variant, part or option a component has that its counterpart lacks is a *Brindle addition*: it MUST be named in its component's module doc on a line `//! Brindle addition (Gn): …`, tied to an approved gap id, and listed in `ui/README.md`'s "Brindle additions" with the same id. A component's closed enums hold only the reference's variants and its listed additions.
- **R9.** Each `brindle-ui` component that takes a click handler, a focus handle or a list of items MUST set its counterpart's semantics (role, name, value, state, place in its set) through `a11y::Semantic::semantics`, and its assistive actions through `a11y::Semantic::on_assistive`; a control a person must name (an icon-only button or toggle, a checkbox, a switch, a progress bar, a dialog) takes its name in its constructor. Nothing outside `ui/src/a11y.rs` calls gpui's accessibility setters (`aria_*`, `on_a11y_action`, `a11y_synthetic_children`, a gpui or AccessKit `Role`). A component whose controls are all composed `brindle-ui` controls is listed as such in the check.

## Anti-patterns

- **A setter grown on the nearest component for a one-off part** (`set_footer_note`, a status badge on a tool row). Instead: the component the reference composes, or a gap proposed to the user (R1, R3).
- **"Follows shadcn" with no URL or commit.** Instead: the pinned reference (R6).
- **Citing `ports R2` as the design-system answer.** The crate boundary says where a component lives, not what it looks like (R2).
- **`.text_color(…)`, `.px_3()` or `.rounded(…)` in `src/agent/view.rs`.** Instead: a component, or a scope the zone's root takes (R5).
- **A flag built as recommended.** Instead: the user's answer, recorded in the design (R3).
- **A new enum variant for a look the reference lacks, with no gap.** Instead: a proposed gap, then a marked and listed addition (R8).
- **`.aria_label(…)` or `.role(…)` in a component or a view, or a control keyed by its index.** Instead: a `Semantics` value through `a11y::Semantic::semantics`, the name in the constructor, and an id from the item's key (R9).

## Enforcement

- `tests/architecture.rs`: `ui_components_name_their_counterpart` (R6: each `ui/src/components/*.rs` but `mod.rs` starts `//! Follows:` with a `https://ui.shadcn.com/` URL, or `//! Gap:` naming a change under `openspec/changes/`, archived or not; `a_component_without_its_counterpart_is_found` tests the search), `agent_views_compose_only` (R5: no `.text_size(`, `.text_color(`, `.bg(`, `.border`, `.rounded`, `.opacity(`, padding or `.font_family(` call in `src/agent/view.rs`, `src/agent/view/`, `src/rule_editor.rs`, `src/terminal_view/waiting.rs`, `src/settings_dialog.rs`, `src/settings_dialog/remotes_view.rs`, `src/settings_dialog/secrets.rs`, `src/settings_dialog/usage.rs` or `src/settings_dialog/var_list.rs`; `a_styling_call_in_a_view_is_found`), `brindle_additions_are_listed` (R8: each listed component enum holds only its reference variants and the additions `ui/README.md` lists, every marked addition is listed and every listed one marked; `an_unlisted_variant_is_found`), `ui_components_set_semantics` (R9: each `ui/src/components/*.rs` that calls `activates(`, `.on_click(` or `.track_focus(`, or builds a gpui `list(`, also calls `.semantics(`, but those listed as composing only `brindle-ui` controls; `a_component_without_semantics_is_found`), and `aria_setters_stay_in_the_applier` (R9: no `.aria_`, `.on_a11y_action(`, `.a11y_synthetic_children(`, `gpui::Role` or `accesskit::Role` in `ui/` or `src/` outside `ui/src/a11y.rs`; `an_aria_setter_outside_the_applier_is_found`).
- The tree a component builds is pinned by the app crate's tree tests (`src/test_support/a11y.rs`, `testing R13`).
- `openspec/config.yaml`'s design rule asks every design that adds or changes UI for the R2 table, and its tasks rule asks a UI task to name its component.
- R1–R4 and R7 rely on review: the `architecture-review` skill reads this doc.

## PR checklist

- [ ] Every part the change draws names the shadcn/ui component or pattern it follows, at the pinned commit.
- [ ] Each difference is a constraint (naming its gpui fact or rule) or a gap the user approved (naming the change and date).
- [ ] Views compose components and set no styling of their own.
- [ ] Each Brindle addition is marked in its component and listed in `ui/README.md` with its gap id.
- [ ] New components start with `//! Follows:` or `//! Gap:`.
- [ ] Interactive components set their counterpart's semantics through `a11y::Semantic`, controls a person must name take the name in their constructor, and item ids come from item keys (R9).

## References

- OpenSpec change `agents-ui-ai-elements` (the audit, the pin and the gaps).
- `ui/README.md`, "Reference", "AI elements" and "Brindle additions".
