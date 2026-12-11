# Spec Delta

## ADDED Requirements

### Requirement: Named hit targets
While hit-target recording is on, an element given a name SHALL record, each frame it paints, its name and its painted bounds in logical window pixels, clipped to the region it paints in. An element clipped to nothing SHALL be recorded as hidden. A window's records SHALL describe its last drawn frame only, and SHALL be readable by the app for that window.

#### Scenario: A button's bounds
- **WHEN** recording is on and a window draws a button named `save`
- **THEN** the window's records hold `save` with the bounds the button was painted at, not hidden

#### Scenario: Scrolled out of view
- **WHEN** recording is on and a named row of a scrolled list is drawn above the list's visible region
- **THEN** the row is recorded hidden

#### Scenario: Gone from the next frame
- **WHEN** a named element is drawn in one frame and not in the next
- **THEN** after the next frame the window's records no longer hold its name

### Requirement: Hit-target recording is off unless enabled
Recording SHALL be off until the app enables it. While it is off, a named element SHALL record nothing, and naming an element SHALL change nothing that is laid out, painted or dispatched, on or off.

#### Scenario: Off by default
- **WHEN** the app never enabled recording and a window draws a named button
- **THEN** the window's records are empty

#### Scenario: Naming changes no layout
- **WHEN** a window draws a row of three buttons, once unnamed and once each named, with recording on
- **THEN** each button is painted at the same bounds both times

### Requirement: Hit-target scopes
An element drawn inside a named scope SHALL be recorded as `SCOPE/NAME`, scopes nesting outermost first.

#### Scenario: A zone's controls
- **WHEN** recording is on and a button named `stop` is drawn inside a scope named `2`
- **THEN** the window's records hold `2/stop`

### Requirement: Components name their inner parts
A component whose pressable parts its owner can't reach SHALL take the names of those parts from its owner: a code block's copy button, a response's code blocks' copy buttons, links and citations (a link recorded at its first character's box), a tab list's faces and close buttons, a menu's entries, a command list's rows, and a prompt input's text area and buttons. A modal overlay SHALL record its backdrop as `backdrop`, bounded by the window.

#### Scenario: A link in a response
- **WHEN** recording is on and a response draws a paragraph whose second link its owner names `link:2.0.1`
- **THEN** the window's records hold `link:2.0.1`, and the centre of its bounds lies over a character of that link's text

#### Scenario: An open dialog's backdrop
- **WHEN** recording is on and a dialog is open in a modal overlay
- **THEN** the window's records hold `backdrop` with the window's bounds

#### Scenario: Unnamed parts
- **WHEN** recording is on and a tab list's owner gives no names
- **THEN** none of its faces or close buttons is recorded
