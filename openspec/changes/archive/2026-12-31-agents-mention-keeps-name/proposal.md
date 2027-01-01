# Proposal

## Why

Choosing a file from the `@` list attaches it and takes the word out of the prompt. A sentence that is about the file then has a hole in it, and the user types the name again.

## What Changes

- Choosing a file still attaches it as a link, and now writes its name out in the text where the `@` word was: `look at @mai` becomes `look at @main.rs `. The user chose the name over the whole path on 2026-12-31; the attachment's row and the link have the path.
- An `@` word that is an attached link's name lists nothing, so enter with the cursor back on it sends the prompt and doesn't attach the file twice. The same name typed once more lists files again, for another file of that name.
- Taking the attachment off leaves the text as it is.

## Capabilities

### Modified Capabilities
- `agent-zones`: what choosing a mentioned file does to the text, and when the list shows.

## Impact

`src/agent/mentions.rs` and `src/agent/model/mention.rs`. No change of the look, the config, or the wire.
