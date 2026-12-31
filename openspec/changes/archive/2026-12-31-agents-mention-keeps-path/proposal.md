# Proposal

## Why

Choosing a file from the `@` list attaches it and takes the word out of the prompt. A sentence that is about the file then has a hole in it, and the user types the path again.

## What Changes

- Choosing a file still attaches it as a link, and now writes its path out in the text where the `@` word was: `look at @mai` becomes `look at @src/main.rs `.
- An `@` word that names a file already attached as a link lists nothing, so enter with the cursor back on it sends the prompt and doesn't attach the file twice.
- Taking the attachment off leaves the text as it is.

## Capabilities

### Modified Capabilities
- `agent-zones`: what choosing a mentioned file does to the text, and when the list shows.

## Impact

`src/agent/mentions.rs` and `src/agent/model/mention.rs`. No change of the look, the config, or the wire.
