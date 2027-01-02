# Design

## Where it goes

All of it is pure code (`fcis R1`–`R3`): the act and its fields in `rules/src/request.rs`, and the two names in `remote-agent/src/acp/v1/known.rs`. Nothing a person sees changes but which requests they are asked about, so there is no design system table. No wire message or state changes: a restart of the core, a crash, and an upgrade find what they did before.

## Decisions

1. **`Act::WebSearch` is an act of its own** (`types`, closed enums), and not a `Fetch` without a URL. So each `match` has to say what a search of the web is, and a `Fetch` always has a URL. The kind that a rule sees stays `fetch`, the agent's own word, as for every kind.
2. **`query` tells them apart.** A request with a `query` may have `mode`, `allowed_domains`, and `blocked_domains`, and no `url` or `prompt`. So nothing can be a search to one reader and a fetch to another. The adapter adds `mode` itself: the captures asked for none, and have `standard` or `extended`.
3. **`Grep` is an `Act::Search`.** Its 15 fields say what to look for, where, and how to show it. None makes it write or run anything, and its tool has no switch that does (`rg --pre` isn't one of them).
4. **What the call said and the request leaves out is a doubt,** as for a search today. A search of the web is held to the same.
5. **A search with no path is of the session's directory.** `Glob` shows names, and `Grep` shows what files hold, so a `Grep` in the home directory would show Brindle's config, which no rule may allow. The session's directory is now looked at when a search says no path. A path that isn't a text is an unknown field.
6. **`paths` stays hidden from an `allow` for a search.** See the proposal's "Out of scope". A rule writes `.rawInput.path == "…"`, and the reference says why `startswith` isn't enough (a link below the folder).
7. **A query isn't looked at for the names of Brindle's files.** It opens none, and `TCP / IP` or `~` in one read as paths. Nor is a `Grep`'s pattern or its `glob`: the one is a text to find, and the other only narrows the path. Which tool it is comes from the name that Claude's own program gives, as the shell does (`PatternSaid`).
8. **A search in `/proc` is a doubt.** Links aren't followed anywhere in the rules, but `/proc/self/root` is a link to everything on every Linux machine, and `Grep` follows it. Any other search's pattern may be a whole path, so the directory that it starts in is looked at as a path is, for `/proc` and for Brindle's own files. Programs read signs in their own ways, and a list of the bad ones is never whole (three reviews each found more). So the folders in a pattern may hold plain characters, `*`, and `?` only, and anything else is in doubt. The pattern is looked at by itself and below the search's path, since each may have a part of the names of Brindle's directories. A pattern that isn't a text is an unknown field.
9. **The warnings try two more requests,** a search of the web and a search with no path, so that a `deny` that fails on one is warned of.

## Risks

- A query is worded by the agent and leaves the machine. A search of files reads any file. Both are in the README and in `docs/permission-rules.md`, "A search can read and can tell".
- A later Claude with a new field is asked about until it is captured, which is the intent.
