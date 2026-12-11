# Proposal

**Depends on:** `ui-accessibility` (the `a11y` primitive and the conversation's `Log` of messages), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `ui-accessibility` left Markdown structure out of its scope. (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

Since `ui-accessibility`, an agent zone's message is one node named by its author, holding the message's plain text. A screen reader reads it as one run of text: a heading, a list, a table and a code block all sound the same, and a link in a response isn't a link at all. `brindle-ui`'s `Response` draws its links as ranges of an `InteractiveText`, which have no element and so no node (the reason `tests/architecture.rs` lists `response.rs` among the components that set no semantics of their own). A long reply is hard to move through, and its links can't be followed from the screen reader.

## What Changes

- A response's blocks become nodes of their kind: headings with their level, lists and list items, tables with rows and cells, code blocks named as code, block quotes.
- Links in a response are link nodes a screen reader can list and follow (as ctrl-click does), each with its target as the description.
- Thoughts, tool lines and their summaries read with the same structure where they hold Markdown.
- The structure is built only while the accessibility tree is active.

## Open questions, to answer before a design

1. **Where the nodes come from:** `Response`'s rendered blocks (each `Part` already carries its source range), or synthetic children built from the parsed Markdown beside the drawn text.
2. **Links inside text:** synthetic link children over `InteractiveText`'s ranges (with their bounds from `TextLayout`), or a text element of `brindle-ui`'s own that gives each link an element.
3. **Message text:** whether the message keeps its single plain-text label beside the structure, or the structure replaces it.
4. **Cost:** a long conversation's nodes against gpui's `list`, which lays out only the rows in view, so only visible messages carry structure.
5. **Code:** whether a code block's lines are separate nodes, and how its copy button is named.
