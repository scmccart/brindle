# Proposal

## Why

The Context card has a fixed width, as its reference has. A limit with a long name, such as `Gemini Models Week` with `2% · resets 6d`, runs past the card's right edge.

## What Changes

- A row whose name and value don't fit on one line has the value on a second line, under the name. The user chose this on 2026-12-31 over a wider card and a shortened name.
- A row that fits is unchanged, and so is the card's width.

## Capabilities

### Modified Capabilities
- `ui-components`: how a row of the Context card fits its width.

## Impact

`ui/src/components/context.rs`.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The Context card's rows | AI Elements' Context, https://ui.shadcn.com/docs/ai-elements/radix/context | Approved gap: a limit section (G10) too long for a line wraps its value under its name. |
