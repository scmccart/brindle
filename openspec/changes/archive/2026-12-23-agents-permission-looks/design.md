# Design

## Decisions

### 1. The line is the last thing before the command, and the directory is above it

The agent words the directory (it is one line, written out, but it is the agent's text), so by the existing rule that nothing the agent words stands between the command and the buttons, it can't stand between the line and the command either. The order is the agent's text, the raw input's box, the directory, `From the request:`, the command, then at most two lines of Brindle's under the command. The property test of `agents-permission-row-order` now says: the part right above the command is the line, there is one line, and what is above the line is anything.

How an agent can't imitate it convincingly: it can write the words `From the request:` and a block labelled `command` in its own text, and they will look the same. What it can't do is put anything after Brindle's own pair, which is always the last two parts above the buttons, and it can't make Brindle's pair go away. A made-up pair is followed by Brindle's, so the person sees the line twice, and the one right above the buttons is the real one. The line's words with a length (`input above: 312 lines`) are only drawn while the real box scrolls, so a made-up input can't pass for the box either: the real box is a Scroll Area with a bar. This is the same guarantee as the command's, and no stronger: Brindle can't stop the agent from writing words.

### 2. The words of the line and the line by the buttons agree

Both come from one pure function, `input_above`: `input above: 312 lines`, or with two inputs (as asked and as it is now) `input above, as it was asked: 312 lines, as it is now: 40 lines`. The line above a command is `From the request (…):`, and the line by the buttons of a request with no command is `Input above: 312 lines (scroll it to see the rest)`. Whether an input's box scrolls depends on how its text wraps, which only the layout knows, so the model gives `DetailPart::FromRequest { inputs }` with every input's length and the view picks the ones that scroll (`from_request_words`).

The accessible text reads `From the request:` before the command, with no length: it reads the whole input.

### 3. The input's box is `INPUT_LINES` (10)

A constant of its own, since a diff's or an output's 16 lines (`DETAIL_LINES`, gap G8) stay. The length is given in lines from the 11th, in characters before. A command's own "This command is N lines long" stays at 16: it isn't in a box.

### 4. A long option wraps, up to six lines

`Button::wrap(lines)` lets a label wrap on up to `lines` lines, the last cut with an ellipsis. `Confirmation` uses it for every action, with six lines, so Codex's 198 characters show whole from a zone about 250 pixels wide, and an option of the server's bound (4,096 characters, `MAX_PERMISSION_NAME`) takes six lines at most. With 16 options at most, that is the largest a request can grow.

What is cut can be read three ways, none of them a hover: the button is named by the whole label, and the request says a cut option whole in a line of its detail above the command (`Option, in full: …`, among the agent's words). Whether a button cut its label is what it drew in its font and width (`Button::cut` shapes the label again in the canvas of its label), never a count of characters; an option's text is written out on one line first (`asked::option_label`, a break as `↵`, hidden characters spelled). A tooltip, with the text up to 800 characters, is only a convenience while it is cut. A name the server cut at its bound (`PermissionOption::cut`, additive on the wire) is said above whether or not the button drew all of what is kept, as `Option (the rest of it isn't kept): …`, since nobody may be told that they read all of it. A button's `Cut` is kept by its place and key, and the server leaves out every option whose id another option has (an answer names its option by id alone), counting them with the others it leaves out. The tooltip is `Tooltip::wide`, 20rem wide with its text wrapped, since gpui lays a tooltip out at its smallest size and the width can't be left to its text. Nothing here is a new place to show text: a sheet of the whole option was thought too much for an option no real agent has sent past 200 characters.

The click guard (`agents-moved-request-guard`) records each button's bounds from a canvas that fills its wrapper, so a taller button is guarded as it is.

### Layers

`input_above`, `from_request_words`, and `action_tip` are pure (fcis R1). `Button::wrap` and `Tooltip::wide` are on gpui alone (ports R2). The view composes `Confirmation` and sets no styling (design R5).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The option buttons | Button, https://ui.shadcn.com/docs/components/radix/button | G43, approved by the user on 2026-12-23: the label wraps on up to six lines, where the reference is `whitespace-nowrap` |
| The long option's tooltip | Tooltip, https://ui.shadcn.com/docs/components/radix/tooltip | G43: 20rem wide with its text wrapped, as the reference's `max-w-xs`; the crate's others stay on one line, since gpui sizes a tooltip at its smallest |
| The line above the command | the muted text of the detail's marks | none |
| The box | Scroll Area, as in `agents-permission-input-scroll` | 10 lines high instead of 16 |

## Risks / Trade-offs

- **A label cut at six lines hides its end** from a person who doesn't hover. The accessible name and the tooltip have it, and Codex's longest shows whole in any zone wider than 250 pixels.
- **The line is words.** An agent that writes the same words above its own block makes two of them; see decision 1.
