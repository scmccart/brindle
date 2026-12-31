## Why

Split Terminal Right and Down and Split Agent Right and Down, in the zone header's menu and the command palette, say what Split Right With Profile… and Split Down With Profile… already offer. They make both lists longer for no new choice.

## What Changes

- The zone header's menu lists Split Right With Profile…, Split Down With Profile…, and Close Zone.
- The command palette lists no split of one kind.
- The four actions stay: their shortcuts, the header's split buttons, `[keybindings]`, the old names `split_zone_right` and `split_zone_down`, and `--action`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `zones`: what the header's menu lists.
- `command-palette`: which splits are listed.
- `agent-zones`: the palette in an agent zone.

## Impact

`src/actions.rs` (the four lose their labels, the existing way to stay out of the palette), `src/zone_view.rs`, the palette's facts, tests, README, and the code map.
