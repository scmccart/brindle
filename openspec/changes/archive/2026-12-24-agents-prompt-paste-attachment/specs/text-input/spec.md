## ADDED Requirements

### Requirement: Inline tokens in a text area
A text area's owner SHALL be able to put a token, an id and a label, at the cursor in place of the selection, and to remove a token or replace it with text. A token SHALL be one unit: the cursor and word moves pass it in one step, and backspace or delete removes it whole. Removing a token by an edit SHALL tell the owner which. Copy SHALL give a token's label. Only the owner SHALL make a token: typed or pasted text never does.

#### Scenario: Moving past a token
- **WHEN** a text area holds `a`, a token labelled `pasted text · 300 lines`, then `b`, with the cursor after the token, and the user presses left
- **THEN** the cursor is between `a` and the token

#### Scenario: Backspace over a token
- **WHEN** the cursor is right after a token and the user presses backspace
- **THEN** the token is gone, the text around it is unchanged, and the owner is told the token's id was removed

#### Scenario: A selection holding two tokens
- **WHEN** the user selects text holding two tokens and types `x`
- **THEN** both tokens are gone, `x` stands in place of the selection, and the owner is told both ids

#### Scenario: Copied
- **WHEN** the user selects `a`, a token labelled `pasted text · 300 lines`, and `b`, and copies
- **THEN** the clipboard holds `apasted text · 300 linesb`

#### Scenario: The owner's edit beside a token
- **WHEN** a text area holds a token and ` see @ma`, and the owner rewrites the text with `@ma` completed to `src/main.rs`
- **THEN** the token is still where it was, and no token's removal is told

#### Scenario: Replaced with text
- **WHEN** the owner replaces a token with `one\ntwo`
- **THEN** the area holds `one\ntwo` where the token was, and the cursor is after it
