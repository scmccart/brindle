## MODIFIED Requirements

### Requirement: Code blocks in the conversation
A fenced or indented code block in an agent message or thought SHALL be drawn in the terminal's font family on the muted surface, keeping its line breaks and indentation, with the first word of its fence's info string as a label. It SHALL have a copy button, reached with the pointer only, that copies the block's content exactly, without its fences. A fenced block naming a supported language SHALL be highlighted in the zone's code colours; any other code block SHALL be drawn plain.

#### Scenario: Fenced code
- **WHEN** the agent's message holds a fence opened with three backticks and `rust`, the line `fn main() {}`, and the closing fence
- **THEN** the message shows `fn main() {}` in the terminal's font family under the label `rust`, `fn` in the zone's keyword colour, and no backticks

#### Scenario: Copying a code block
- **WHEN** the user presses the copy button of a code block holding two indented lines
- **THEN** the clipboard holds those two lines exactly, indentation and final line break included, and no fence

#### Scenario: An unknown language
- **WHEN** the agent's message holds a fence opened with `brainfudge` and the line `+[>+<-]`
- **THEN** the block is labelled `brainfudge` and drawn plain

#### Scenario: No language
- **WHEN** the agent's message holds a fence with no info string around `#!/bin/sh` and `echo hi`
- **THEN** the block is drawn plain: no language is guessed from its content

## ADDED Requirements

### Requirement: Highlighting changes no copy
Highlighting SHALL NOT change what a code block's copy button, a file change's copy or Copy Last Code Block copies.

#### Scenario: Copying a highlighted block
- **WHEN** the user presses the copy button of a highlighted `rust` block
- **THEN** the clipboard holds the block's content exactly, as it would unhighlighted

### Requirement: Highlighted languages
A code block's language SHALL be found, without regard to case, from a fence's first word, and for a file from its path's extension or, failing that, its file name. The supported languages SHALL be at least bash, c, cpp, csharp, css, dart, diff, dockerfile, go, graphql, hcl, html, ini, java, javascript, json, jsx, kotlin, latex, lua, makefile, markdown, php, powershell, python, ruby, rust, sql, swift, toml, tsx, typescript, xml and yaml.

#### Scenario: PowerShell
- **WHEN** the agent's message holds a fence opened with `pwsh` around `Get-ChildItem -Path $HOME`
- **THEN** the block is highlighted as PowerShell

#### Scenario: A JSX file
- **WHEN** a tool call holds a file change of `/p/App.jsx` adding `return <div className="a">{x}</div>;`
- **THEN** its lines are highlighted as JSX, `div` in the tag colour

#### Scenario: A Terraform file
- **WHEN** a tool call holds a file change of `/p/main.tf`
- **THEN** its lines are highlighted as HCL

#### Scenario: Not languages
- **WHEN** the agent's message holds fences opened with `console` and with `terminal`
- **THEN** both blocks are drawn plain

### Requirement: Language aliases
A fence's first word SHALL also name a language by an alias: `js`, `md`, `py`, `sh`, `shell`, `shellscript`, `ts`, `yml`, `zsh`, `rs`, `golang`, `c++`, `cs`, `kt`, `rb`, `jsonc`, `htm`, `patch`, `tex`, `math`, `terraform`, `tf`, `gql`, `ps1`, `pwsh` and `ps`.

#### Scenario: An alias
- **WHEN** the agent's message holds a fence opened with `TS` around `const a: number = 1`
- **THEN** the block is highlighted as TypeScript

#### Scenario: A file name
- **WHEN** a tool call holds a file change of `/p/Dockerfile`
- **THEN** its lines are highlighted as a Dockerfile

#### Scenario: A math fence
- **WHEN** the agent's message holds a fence opened with `math` around `\frac{a}{b}`
- **THEN** the block shows its source, labelled `math`, highlighted as LaTeX, and no typeset formula

#### Scenario: A diagram fence
- **WHEN** the agent's message holds a fence opened with `mermaid` around `graph TD; A-->B`
- **THEN** the block shows its source, labelled `mermaid`, plain, and no diagram

### Requirement: Highlighting while code streams
A highlighted block that is still streaming SHALL keep the colours of the lines already highlighted as text arrives, and SHALL highlight new lines from where the earlier ones left off, not the whole block again. A block SHALL be drawn plain until its highlight is ready, and its newest line MAY be drawn plain until the next highlight arrives. Highlighting SHALL NOT be done on the window's UI thread, and SHALL NOT hold up the output of other tabs and zones in the same window.

#### Scenario: A streaming fence
- **WHEN** the agent streams a fence opened with `python` and, one line at a time, 200 lines of code
- **THEN** each line, once a later line has arrived after it, is shown highlighted, and the lines highlighted earlier keep their colours

#### Scenario: A shell beside a highlighting zone
- **WHEN** an agent zone streams a reply holding a 2,000-line fenced `typescript` block and the user types in a local shell zone in the same window
- **THEN** each key's echo shows in the shell as promptly as it does beside an idle agent zone, give or take the time one frame takes to draw

### Requirement: Highlighting is bounded
A block SHALL be highlighted up to its 2,000th line and its first 256 KiB, and SHALL stop at a line longer than 4,096 bytes; the rest of the block SHALL be drawn plain and stay fully shown and copyable. A line the highlighter can't read SHALL end highlighting there, the rest plain, with no other effect on the zone.

#### Scenario: A long block
- **WHEN** the agent's message holds a fenced `json` block of 3,000 lines
- **THEN** its first 2,000 lines are highlighted, the last 1,000 are drawn plain, and the copy button copies all 3,000

#### Scenario: A minified line
- **WHEN** a fenced `javascript` block's third line is 50,000 bytes long
- **THEN** its first two lines are highlighted and the rest is drawn plain

### Requirement: Highlighted file changes
A file change's lines SHALL be highlighted in the language its path names: its context and removed lines as the file before the change, its context and added lines as the file after it, each hunk on its own. Signs, line numbers and the added and removed backgrounds SHALL be drawn as they are without highlighting. A path naming no supported language SHALL be drawn plain.

#### Scenario: A modified Rust file
- **WHEN** a tool call's sheet shows a `modify` of `/p/main.rs` removing `let a = 1;` and adding `let a = 2;`
- **THEN** both lines show `let` in the keyword colour, the removed one with `−` on the destructive tint and the added one with `+` on the muted colour

#### Scenario: In a permission request
- **WHEN** a permission request shows the same `modify`
- **THEN** its lines are highlighted as the sheet's are

#### Scenario: An unknown file type
- **WHEN** a tool call holds a file change of `/p/notes.xyz`
- **THEN** its lines are drawn plain, with their signs and numbers

### Requirement: Highlighted text attachments
A text attachment opened in the zone's sheet SHALL be highlighted in the language its name names, within the same bounds as other code; a name naming no supported language SHALL be drawn plain.

#### Scenario: An attached source file
- **WHEN** the user opens a text attachment named `main.py`
- **THEN** the sheet shows its text highlighted as Python

### Requirement: Output and labels stay plain
Command output, a tool call's title, its raw input and result, a review's report and inline code in a message SHALL NOT be syntax highlighted.

#### Scenario: Output of a cat
- **WHEN** a tool call runs `cat src/main.rs` and its output is shown
- **THEN** the output is drawn plain
