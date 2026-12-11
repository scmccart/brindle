# Proposal

**Depends on:** `agents-code-highlighting` (math fences shown as highlighted LaTeX source, `mermaid` fences as plain source, until this change).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-11).** Split from `agents-code-highlighting` (its design decision 11), which took G12's syntax highlighting and left math and diagrams here because each is a larger question than highlighting. This change has no design, specs or tasks yet.

## Why

AI Elements' Message renders Markdown with Streamdown, which typesets math (`$…$`, `$$…$$` and `math` fences, with KaTeX) and draws `mermaid` fences as diagrams. Agents use both: formulas in explanations, flowcharts and sequence diagrams in plans. Brindle shows their source. G12 of `agents-ui-ai-elements` (approved 2026-12-03) asked for a change to weigh them.

## What Changes

- Typeset math in agent messages and thoughts, inline and display, or decide to keep it as source.
- Draw Mermaid diagrams (at least flowcharts and sequence diagrams), or decide to keep them as source.
- Either way, the source stays one action away (copy, or a toggle to source), and a formula or diagram that can't be drawn falls back to its source code block.

Open questions, to answer before a design:
1. **Math layout.** gpui draws text and quads but has no math layout. Options: a TeX-subset layout written for gpui (boxes, fractions, scripts, radicals, stretchy delimiters) with a math font carrying an OpenType MATH table (Latin Modern Math or STIX Two, OFL-1.1, to check against MIT OR Apache-2.0 distribution); rendering to SVG with a Rust typesetter (Typst's crates: Apache-2.0, many dependencies and megabytes) and drawing it as an image through `resvg`, already in `Cargo.lock` through gpui; or source, labelled. Each weighed on size, build time, the lock rule and Windows.
2. **Diagram layout.** Mermaid's languages need a graph layout (layered for flowcharts, lanes for sequence diagrams) and a renderer. No Rust crate has been verified to parse and lay out Mermaid; options are one found and vetted, a subset written for Brindle (flowchart and sequence only, on a layered layout crate), or source, labelled. An SVG drawn as an image keeps `brindle-ui` free of the dependency.
3. **Inline math parsing.** `pulldown-cmark`'s math option (`$` and `$$`) changes how existing text parses (a price like `$5 and $6`); whether to turn it on, and how a false match falls back.
4. **Where it lives.** As `agents-code-highlighting` did: the app crate, behind one door, off the UI thread with a cache; `brindle-ui` takes the result as plain data (an image or laid-out runs) under a new component or a Code Block variant, which is a design-system gap (`design R3`).
5. **Theming and copying.** Diagram colours from the zone's tokens; what copy gives (the source); how a large diagram fits the zone's width (scale, scroll or open in the sheet).

## Capabilities

### Modified Capabilities
- `agent-zones`: math and diagrams in messages and thoughts.
- `ui-components`: a component (or Code Block part) for a typeset formula or a diagram.

## Impact

- `src/agent/markdown.rs` (math parsing), a new module beside `src/agent/highlight/`, `ui/src/components/`.
- `Cargo.toml`, `Cargo.lock`: whatever the design chooses, under the lock rule; fonts or other data under licences compatible with MIT OR Apache-2.0, listed in the packages' notices.
