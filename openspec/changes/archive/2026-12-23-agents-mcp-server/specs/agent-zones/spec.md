# Spec Delta

## ADDED Requirements

### Requirement: Sent files in the conversation
Files an agent sent to the user SHALL show in the conversation where they were sent, outside any step group: a line saying how many, the caption, and for each file a row with its name and its size. A file that can't be shown SHALL have a row with its name, and why on a line under it. While the files of a conversation loaded again are still being looked at, the entry SHALL say so with their names.

#### Scenario: Two files with a caption
- **WHEN** an agent sends `chart.png` and `report.pdf` with the caption `Before and after`
- **THEN** the conversation shows `Sent 2 files`, the caption, and a row for each with its name and size

#### Scenario: Between steps
- **WHEN** an agent runs two commands, sends a file, and runs two more
- **THEN** the conversation shows a step group, the sent file, and another step group

#### Scenario: Sent while Brindle was closed
- **WHEN** an agent sends a file while no Brindle window is attached, and the user opens its zone later
- **THEN** the conversation shows the file where it was sent

#### Scenario: Gone after a reload
- **WHEN** a conversation is loaded again, and a file its agent sent is gone
- **THEN** the file's row shows its name, and the line under it says that the file isn't there

### Requirement: Long texts beside a sent file
What a sent file's row says besides the file's name SHALL take none of the name's room but what the size needs, however long it is. A caption SHALL show at most its first 20 lines, and how many more it has.

#### Scenario: A long reason
- **WHEN** a press on the row of `report.pdf` finds that the file, or a folder above it, is a link now
- **THEN** the row reads `report.pdf`, whole, with the reason under it, and its tooltip has the path and the reason

#### Scenario: A caption of line breaks
- **WHEN** an agent sends a file with a caption of 23 lines
- **THEN** the conversation shows the first 20, then `3 more lines`, then the file's row

### Requirement: Showing a sent file in its folder
For an agent on the machine Brindle runs on, a sent file's row SHALL be a link. Pressing it SHALL show the file selected in its folder in the system's file manager, or its folder alone where the file manager can't select. It SHALL NOT open the file, run it, or interpret its contents. When the file can't be shown, its row, and no other, SHALL say why.

#### Scenario: A report on this machine
- **WHEN** a local agent sent `/p/report.pdf`, and the user presses its row
- **THEN** the file manager shows the folder `/p` with `report.pdf` selected

#### Scenario: A page
- **WHEN** the user presses the row of the sent file `report.html`
- **THEN** the file manager shows it, and no browser opens

#### Scenario: Gone since
- **WHEN** a local agent sent a file that was deleted afterwards, and the user presses its row
- **THEN** the row says the file is gone, and no file manager opens

#### Scenario: Another conversation's file
- **WHEN** entry 2 of the main conversation says that its file is gone, and the user opens a subagent whose entry 2 is a file that is there, or starts a new conversation
- **THEN** no row there says that its file is gone

#### Scenario: A program named for tests
- **WHEN** `BRINDLE_FOLDER_OPENER` names a program, and the user presses the row of `/p/report.pdf`
- **THEN** that program is run with `/p/report.pdf` as its one argument, and `BRINDLE_LINK_OPENER` isn't used

### Requirement: Showing a sent file from the keyboard
The `agent_show_sent_file` action SHALL list the files of the conversation shown whose rows are links, the newest entry's first, each file once, by its name and its path. Choosing one SHALL do what a press on its row does, and when the file can't be shown the window's notice line SHALL say why as well as the row. The command palette SHALL list the action as Show Sent File in Folder… only while there is such a file. A sent file's row SHALL NOT be a focus stop.

#### Scenario: One of several
- **WHEN** a local agent sent `/p/a.png` and `/p/b.png` together and `/p/c.png` later, and the user runs Show Sent File in Folder…
- **THEN** the list has `c.png`, `a.png`, and `b.png`, each with its path, and choosing `b.png` shows it in its folder

#### Scenario: Gone, and out of view
- **WHEN** the user chooses a file from the list that has been deleted
- **THEN** the notice line names the file and says that it is gone, and so does its row

#### Scenario: Nothing leads anywhere
- **WHEN** the conversation shown has no sent file, or only a remote's, or only ones that can't be shown
- **THEN** the command palette doesn't list Show Sent File in Folder…

### Requirement: Where a remote's sent file is
For an agent on a remote, a sent file's row SHALL name the remote and the file's path there on a line under the file's name, written as the zone writes directories of that remote, and SHALL NOT be a link.

#### Scenario: On a remote
- **WHEN** the home directory on `A8` is `/home/u`, and an agent there sent `/home/u/out/report.pdf`
- **THEN** its row reads `report.pdf`, whole, with its size, and `A8:~/out/report.pdf` under it

### Requirement: A permission Brindle answered
A tool call whose permission Brindle answered itself SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say, in place of an option's name, that Brindle allowed `send_files`, in words that nothing the agent sends can change.

#### Scenario: Brindle's own tool
- **WHEN** Claude asks permission to use Brindle's `send_files`
- **THEN** no request is shown, the tab isn't marked, and the call's line says `Brindle allowed send_files`

#### Scenario: Another title afterwards
- **WHEN** Brindle allowed a call, and the agent then gives it the title `rm -rf ~`
- **THEN** the call's line reads `rm -rf ~` and still says `Brindle allowed send_files`

#### Scenario: Another server's tool
- **WHEN** Claude asks permission to use a tool titled `brindle: send_files` from a server that isn't Brindle's
- **THEN** the request is shown and waits for the user

## MODIFIED Requirements

### Requirement: Conversation items that aren't selectable
Tool call lines, permissions, notices, failures, markers, sent files, and the plan SHALL NOT be selectable: a press on one SHALL start no selection.

#### Scenario: A press on a tool line
- **WHEN** text is selected in an agent message and the user presses on a tool call line's title
- **THEN** no new selection starts, and nothing is selected in the conversation
