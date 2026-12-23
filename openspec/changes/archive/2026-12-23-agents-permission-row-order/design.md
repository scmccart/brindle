# Design

## Decisions

### 1. The order, and no measure of distance

`asked::request` puts the parts in this order: the call's detail, which the agent words (its text, diffs, output, and files); the fields of the raw input; the input the call has now, when an update changed it; the command's directory; the command; and at most two lines under it, that its end isn't kept, and that it is long. Those two lines are Brindle's own words but for a number.

The list follows its end, so the buttons and what is right above them are in view. Nothing the agent words stands between the command and the buttons, so nothing it sends can push the command away. The command itself is drawn whole, however long: its end is by the buttons, and the line under it says how long it is and that its start is above.

A title that is the command stands for it only when the row draws nothing else: no description, content, field, directory, or mark. An earlier version estimated whether the title was near enough. A review got round it twice (the directory wasn't counted, and a text grew when its characters were written out), so the rule measures nothing.

The directory is the agent's text too, so it is above the command, on one line with each break as `↵`, whole however long.

### 2. A subagent's title

`Pending::heading` gives `NAME asks: TITLE`. When the title is the command it gives `NAME asks to run a command`: the command is right above the buttons, so the title needn't repeat it, and no word of the agent's follows the name. The name is one line, written out, cut to 60 characters with an ellipsis. Such a title never stands for the command.

### 3. What was lost is said

- **A `toolCall` that doesn't decode** is kept as it was sent, bounded as a raw input is, with `AskedRun::Garbled`. A closed variant, not `Unread`: it needn't be a command.
- **Content and locations that can't be read** count in the call's `more`, as items past the bounds do. The same update again counts the same.
- **A call that isn't held** is `Call::Gone`, in the conversation that asked as in the main one.
- **Locations** are kept up to 32 with no count of the rest. A list of 32 says that there may be more. A count would need a new field on every tool call.
- `NoDetails` is said only when no mark says that something is missing.

### 4. A raw input that reading would change

The log keeps a raw input as text, whether the agent sent an object or a string. One that doesn't write back to what was sent, but for white space, shows as sent: a repeated key, of which a JSON reader keeps the last, or a number too long to hold.

### 5. A request's directory, read whole

`ToolDetail::directory` is decoded beside `command`, from the whole `rawInput`. The log's text of it may be cut, and what was cut can't be read: an older directory would then stay on the row. A `cwd` that isn't a text leaves the command with none, and shows as it was sent among the fields. The older input a call holds is still read from the log's text for its command; one that was cut reads as "can't be read", never as another command.

### Layers

`src/agent/asked.rs`, the decoder, and the reducer's decisions stay pure (fcis R1). `Call`, `Heading`, `RequestedCall`, and `Says` are closed enums (types R1).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The command, last | Code Block, https://ui.shadcn.com/docs/components/code-block, as before | none; only its place moves |
| The directory and the notes | the muted text of the detail's marks, as before | none |
| A subagent's title | Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | none; only its words change |

## Risks / Trade-offs

- **Everyday command rows are longer.** Claude, Copilot, and Antigravity title a request with its command and send a description or another field with it, so the command shows twice.
- **A block in the agent's text can still look like Brindle's**, above the real one. A line that sets the agent's text apart is the user's decision.
