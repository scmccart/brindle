# Design

## Decisions

### 1. A cut never counts as shown, and a scroll does only when it is said

`agents-permission-command` counts a field as shown only when it is drawn whole. In a box that scrolls, part of the input is out of view. It counts as shown because the person can reach all of it in place, and because the box says that there is more:

- The scrollbar shows as long as the box can scroll, with no pointer near it.
- The header says how long the input is as drawn, in Brindle's words: its lines when there are more than 16, else its characters (one very long line).
- The box is as tall as 16 lines with their padding, so a longer input always shows part of its next line, or the space where a blank one is.

So an input whose first 16 lines look complete can't hide the rest. Blank lines and direction-turning characters are written out before the input is measured, and long lines wrap, as before.

The pure model gives the words (`DetailPart::Input { code, length }`), and the property test counts an input only when they are right. Whether the input is longer than the box depends on how it wraps, which only the layout knows, so the view decides whether to use them (`ScrollAreaState::scrolls`).

### 2. With no command, the length is by the buttons

When a request names no command, or one that can't be read, the input is what is approved. A row can draw two inputs: the one it was asked with, and the one its call has now. So the parts end in a `DetailPart::InputLength` for each, tied to its input by `InputOf`: `This input is 312 lines long: scroll it to see the rest`, or with two, `The input as it was asked is …` and `The input as it is now is …`. The view draws each only while that input's box scrolls. The dump's `detail=` doesn't count it, and the accessible text leaves it out, since it reads the whole input.

### 3. The wheel

A gpui scroll container moves and lets the event through, so the box and the conversation would both move. `ScrollArea` handles the wheel itself. It takes a step when it can move that way, and otherwise lets it through to the conversation.

gpui doesn't report when a wheel's scroll starts or ends: every step says `Moved`. It does give the pointer's position and a clock. A step within half a second of the last one, with the pointer still, goes on with the same scroll, which is how Chromium decides it. So a conversation that is being scrolled isn't caught by a box that comes under the pointer. The same rule means that after the conversation took over at the box's end, a step back goes to the conversation too, until the pointer moves or half a second passes.

### 4. The keyboard

The reference's viewport has a focus ring, and browsers make a scroll container a stop. The box is a stop just before its request's buttons, only while it scrolls. The arrow keys, page up and down, home, end, and space scroll it. It takes focus only by Tab: a press doesn't move focus.

The zone's `AgentView` keeps a box for each input drawn, by the conversation it is drawn in, whose request it is, its entry, and which input it is, so a redraw keeps the place read, and an input that goes takes its box and its stop with it.

### Layers

`wheel_step`, `key_offset`, and the words are pure (fcis R1). `ScrollArea` is a component on gpui alone (ports R2), and the app composes it through `CodeBlock` (design R5).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The box | Scroll Area, https://ui.shadcn.com/docs/components/radix/scroll-area | constraints: the wheel is the component's own (gpui lets it through), and it is a group while it scrolls (a stop with no node isn't read) |
| Its bar | `ScrollBar`, as the conversation's; `type="auto"`, shown while it can scroll | constraint: the thumb is `muted_foreground`, since a theme's opaque `border` has a contrast of 1.03 on the request's tint |
| The block round it | Code Block, https://ui.shadcn.com/docs/components/code-block | G42, approved by the user on 2026-12-23: a Scroll Area as its content, and the length in its title |
| The line by the buttons | the muted text of the detail's marks | none |

## Risks / Trade-offs

- **The box's place is kept, not its content's.** When an agent changes the call's input while the request waits, the new input's box keeps the offset the old one had. The row says that the input changed.
- **Half a second is a guess about a person's hand**, though it is the browsers' too.
