## ADDED Requirements

### Requirement: Rules can allow a search of the web
A fetch whose raw input has a `query` and no URL SHALL be a search of the web, which an `allow` rule can allow. A rule SHALL see its kind as `fetch`. No rule SHALL allow one that also has a URL or a prompt.

#### Scenario: Any search of the web
- **WHEN** a rule allows `.kind == "fetch" and .rawInput.query != null`, and Claude's `WebSearch` asks with the raw input `{"query": "rust programming language", "mode": "standard"}`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A rule for a page
- **WHEN** a rule allows `.kind == "fetch" and .rawInput.url == "https://example.com"`, and the same search is asked for
- **THEN** the request waits for a person

#### Scenario: A search that is a fetch too
- **WHEN** a rule allows `.kind == "fetch"`, and a request's raw input, or its tool call's, has both `query` and `url`
- **THEN** the request waits for a person

### Requirement: Rules can allow a search of what files hold
An `allow` rule SHALL be able to allow Claude's `Grep` by its raw input, with the fields that the captures show: what to look for, where, in which files, and how it is shown.

#### Scenario: One folder
- **WHEN** a rule allows `.kind == "search" and .rawInput.path == "/usr/include"`, and `Grep` asks to search `/usr/include` for `needle` with `glob`, `-i`, and `-C`
- **THEN** the agent receives the `allow_once` option

#### Scenario: Another folder
- **WHEN** the same rule meets a `Grep` of `/usr`
- **THEN** the request waits for a person

### Requirement: No rule allows a search that reaches Brindle's own files
No rule SHALL allow a search of a directory that is, holds, or is in one of Brindle's own. A search that says no path SHALL count as one of the session's directory. Links SHALL count by the name they are given, but for those in `/proc`: no rule SHALL allow a search there.

#### Scenario: A search of the home directory
- **WHEN** a session is in the user's home directory, a rule allows `.kind == "search"`, and `Grep` asks to search with no path
- **THEN** the request waits for a person

#### Scenario: A link to everything
- **WHEN** a rule allows `.kind == "search"`, and `Grep` asks to search `/proc/self/root`
- **THEN** the request waits for a person

#### Scenario: A search elsewhere
- **WHEN** the same session's `Grep` asks to search `w` in the home directory, which holds nothing of Brindle's
- **THEN** the agent receives the `allow_once` option

### Requirement: No rule allows a search whose pattern may lead elsewhere
The pattern of Claude's `Grep` SHALL be a text, and never a path. No rule SHALL allow any other search whose pattern goes up, starts in a directory that no rule may allow a search of, or has a directory in it with a sign other than `*` and `?`.

#### Scenario: A sign in the name of a directory
- **WHEN** a rule allows `.kind == "search"`, and `Glob` asks for `/home/u/.conf?g/brindle/*`, `{/proc,/w}/self/root/**`, or `/w/*/../../proc/**`
- **THEN** the request waits for a person

#### Scenario: A text that looks like a path
- **WHEN** a rule allows `.kind == "search" and .rawInput.path == "/w"`, and `Grep` asks to search `/w` for `// TODO`
- **THEN** the agent receives the `allow_once` option
