# Proposal

## Why

The red bar beside a failed command stays at the same rows when a full-screen program such as vim opens, beside text that has nothing to do with it, until the command scrolls away or is cleared.

## What Changes

- No bar is drawn while a program has the alternate screen up. The bars are back with the normal screen.

## Capabilities

### Modified Capabilities
- `shell-integration`: when a failed command's bar is drawn.

## Impact

`Marks::failed_spans` in `term-core/src/shell_integration.rs`, and its one caller in `src/terminal_element.rs`.
