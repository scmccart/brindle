## MODIFIED Requirements

### Requirement: Code blocks in the conversation
A fenced or indented code block in an agent message or thought SHALL be drawn in the terminal's font family on the muted surface, keeping its line breaks and indentation, with the first word of its fence's info string as a label. It SHALL have a copy button, reached with the pointer only, that copies the block's content exactly, without its fences. A fenced block naming a supported language SHALL be highlighted in the zone's code colours, within its bounds; any other SHALL be drawn plain.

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
A block SHALL be highlighted up to its 2,000th line and its first 256 KiB, and SHALL stop at a line longer than 4,096 bytes, at 20,000 coloured pieces, and where the code nests deeper than the highlighter keeps (128 KiB of state); the rest of the block SHALL be drawn plain and stay fully shown and copyable. A file change SHALL have 20,000 coloured pieces in all. A line the highlighter can't read SHALL end highlighting there, the rest plain, with no other effect on the zone.

#### Scenario: A long block
- **WHEN** the agent's message holds a fenced `json` block of 3,000 lines
- **THEN** its first 2,000 lines are highlighted, the last 1,000 are drawn plain, and the copy button copies all 3,000

#### Scenario: A minified line
- **WHEN** a fenced `javascript` block's third line is 50,000 bytes long
- **THEN** its first two lines are highlighted and the rest is drawn plain

### Requirement: A block that costs too much is cut
A block that costs two seconds more of a processor's time than ordinary code of its size SHALL be drawn plain from there. How busy the machine is SHALL NOT count: ordinary code SHALL be highlighted to its end, later on a slower or busier machine.

#### Scenario: A busy machine
- **WHEN** the agent's message holds fenced `rust` blocks of ordinary code while other programs keep every processor busy, so that each block takes many seconds
- **THEN** every block is highlighted to its end

#### Scenario: A block made to be slow
- **WHEN** a fenced `python` block's lines each cost the highlighter fifty times what ordinary code of their size does
- **THEN** the block keeps the colours it has once it has cost two seconds too much, the rest is drawn plain, and its text is whole

### Requirement: A cut block stays cut
A block cut for its cost SHALL stay cut however it comes back: rewritten, put out of what the zone keeps and taken in again, scrolled to, or after another prompt. A zone SHALL remember what 4,096 blocks it no longer keeps cost, forgetting the ones that cost least first. Another session in the zone, which only the person starts, SHALL begin anew.

#### Scenario: A cut block comes back
- **WHEN** a block was cut, and the person scrolls away and back, or sends another prompt
- **THEN** the block is not highlighted again

#### Scenario: Another session
- **WHEN** the agent has exited and the person starts a new conversation in the zone, whose second entry is a fenced `rust` block, as the old one's cut second entry was
- **THEN** the new block is highlighted

### Requirement: Zones take turns to highlight
There SHALL be no limit on how much a zone highlights in all. One highlighting job SHALL run at a time in the whole app, ending after a quarter of a second or the line it is on, and between two jobs of one zone every other zone that waits SHALL have a turn. A zone whose code is in view SHALL go before one whose code is not, but not twice while that one waits. Within a zone, the code in view SHALL go first. A job SHALL be stopped when its zone closes.

#### Scenario: A zone of slow blocks beside another
- **WHEN** one zone's conversation holds thousands of blocks that are slow to highlight and another zone's agent sends a fenced `rust` block
- **THEN** the other zone's block is highlighted after at most one job of the first zone

#### Scenario: A long conversation
- **WHEN** a conversation of ordinary code takes more than a minute of highlighting in all
- **THEN** its next block is highlighted as its first was

#### Scenario: A zone closes
- **WHEN** a zone closes while its highlighting job runs
- **THEN** the job ends at the line it is on, and the next zone has its turn

### Requirement: More code than a zone highlights at once
A zone SHALL colour at most 40,000 pieces of code in one redraw, in the order it draws them, and SHALL keep the colours of at most 2,000 blocks and 16 MiB. Code past either SHALL be drawn plain. Code in view, in the main conversation, a subagent's, or the sheet, SHALL take the room of code that is not, and SHALL NOT take that of other code in view.

#### Scenario: A subagent's code
- **WHEN** the main conversation holds more code than the zone keeps and the person opens a subagent's conversation holding a fenced `rust` block
- **THEN** the block is highlighted

#### Scenario: Code that appears in place
- **WHEN** the zone keeps all it can and a fence in view that opened as `rus` becomes `rust`
- **THEN** it is highlighted without a scroll

#### Scenario: Many dense blocks in one list
- **WHEN** a list in the agent's message holds twelve fences, each with 10,000 coloured pieces
- **THEN** the first ones, up to 40,000 pieces, are drawn highlighted and the others plain

### Requirement: Highlighted file changes
A file change's lines SHALL be highlighted in the language its path names: its context and removed lines as the file before the change, its context and added lines as the file after it, each hunk on its own. Signs, line numbers and the added and removed backgrounds SHALL be drawn as they are without highlighting. A path naming no supported language SHALL be drawn plain.

#### Scenario: A modified Rust file
- **WHEN** a tool call's sheet shows a `modify` of `/p/main.rs` removing `let a = 1;` and adding `let a = 2;`
- **THEN** both lines show `let` in the keyword colour, the removed one with `−` on the destructive tint and the added one with `+` on the muted colour

#### Scenario: In a permission request
- **WHEN** a permission request shows the same `modify`
- **THEN** its lines are highlighted as the sheet's are

#### Scenario: In a subagent's request
- **WHEN** two subagents' permission requests, each to `modify` `/p/main.rs`, show in the main conversation
- **THEN** the lines of each are highlighted, each request's as its own

#### Scenario: An unknown file type
- **WHEN** a tool call holds a file change of `/p/notes.xyz`
- **THEN** its lines are drawn plain, with their signs and numbers

### Requirement: Highlighted text attachments
A text attachment opened in the zone's sheet SHALL be highlighted in the language its name names, within the same bounds as other code; a name naming no supported language SHALL be drawn plain.

#### Scenario: An attached source file
- **WHEN** the user opens a text attachment named `main.py`
- **THEN** the sheet shows its text highlighted as Python

### Requirement: Output and labels stay plain
Command output, a tool call's title, its raw input and result, a review's report, a fence in the agent's plan, and inline code in a message SHALL NOT be syntax highlighted.

#### Scenario: A fence in a plan
- **WHEN** the agent's plan is Markdown holding a fence opened with `rust`
- **THEN** the plan shows the code plain, under its label

#### Scenario: Output of a cat
- **WHEN** a tool call runs `cat src/main.rs` and its output is shown
- **THEN** the output is drawn plain
