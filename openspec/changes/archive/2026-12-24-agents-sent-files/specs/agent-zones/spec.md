# Spec Delta

## ADDED Requirements

### Requirement: Thumbnails of sent images
A thumbnail SHALL keep the image's proportions, SHALL be fetched when its row is in or near the visible part of the conversation, without a scroll, and only then, and SHALL show a placeholder of the same size until it arrives, so the conversation doesn't move.

#### Scenario: Not fetched out of view
- **WHEN** a restored conversation holds 40 sent images far above the visible rows
- **THEN** none of them is read until the user scrolls near them

#### Scenario: Loaded again
- **WHEN** a conversation is loaded again with its end in view, and an image there is only found to be one after it was drawn
- **THEN** its thumbnail is fetched, though nobody scrolled

#### Scenario: Back from a subagent
- **WHEN** the user goes from a conversation with an image in view to a subagent's before the thumbnail came, and back
- **THEN** the thumbnail is fetched

#### Scenario: A narrow zone
- **WHEN** a zone is too narrow for three thumbnails side by side
- **THEN** they wrap onto more rows, and none is cut off

#### Scenario: From a remote agent
- **WHEN** an agent zone on a remote shows images its agent sent
- **THEN** the thumbnails show as they would for a local agent

### Requirement: Where a sent image is from
The tooltip of a thumbnail, and of the name in the image view, SHALL have the image's whole name, the path it was sent from, and for an agent on a remote the remote, written as a sent file's row writes them. Once the image was shown in its folder, it SHALL also have the download's path, or why it couldn't be shown.

#### Scenario: Two images of one name
- **WHEN** an agent on `A8` sent `~/a/chart.png` and `~/b/chart.png`, and the pointer rests on the second thumbnail
- **THEN** its tooltip has `chart.png` and `A8:~/b/chart.png`

### Requirement: The image view
Pressing a sent image's thumbnail SHALL open the image over the zone, scaled to fit and never enlarged past its own size, with its name (its tooltip the thumbnail's), its place among the images, previous and next buttons, Show in Folder, and a close button. While it loads the view SHALL show how much has arrived. Escape, the close button, or a press outside the image SHALL close it, and focus SHALL return to where it was. Other zones SHALL stay usable.

#### Scenario: Opened
- **WHEN** the user presses the second of three thumbnails
- **THEN** that image fills the zone, with `2 of 3`

#### Scenario: Escape closes it
- **WHEN** the image view is open during a turn and the user presses escape
- **THEN** the view closes, focus is back where it was, and the turn goes on

#### Scenario: Another zone
- **WHEN** the image view is open in one zone of a split tab
- **THEN** the other zone is uncovered and takes input, and a press in the view gives the view the keys again

#### Scenario: No longer kept
- **WHEN** the user opens an image whose copy the server has removed
- **THEN** the view says the image is no longer kept, and still offers Show in Folder

#### Scenario: Cleared
- **WHEN** the image view is open and the conversation is cleared
- **THEN** the view closes

### Requirement: Opening a sent image from the keyboard
The `agent_open_sent_image` action SHALL open the newest image sent in the conversation shown. The command palette SHALL list it as Open Sent Image only while there is one.

#### Scenario: From the keyboard
- **WHEN** an agent sent `a.png`, then `b.png`, and the user runs Open Sent Image and presses the left arrow
- **THEN** the view opened with `b.png` as `2 of 2`, and shows `a.png`

#### Scenario: Nothing to open
- **WHEN** the conversation shown has no sent image
- **THEN** the command palette doesn't list Open Sent Image

### Requirement: A request and the image view
A permission request or a question that comes while the image view is open SHALL close it, so that it isn't hidden, with focus where it was, or in the prompt when that was a request's button. One that already waited SHALL NOT keep an image from opening, nor close it.

#### Scenario: A permission request while it is open
- **WHEN** the image view is open and the agent asks for permission to run a tool
- **THEN** the view closes, focus is back where it was, and the request is shown in the conversation as it is without a view

#### Scenario: Opened while a request waits
- **WHEN** a permission request waits, and the user presses the thumbnail of the image it is about
- **THEN** the image opens and stays open while that request waits, and closes when another one comes

### Requirement: A key meant for a sent image
When Brindle closed the image view by itself, the keys that the view answers (Escape, the left and right arrows, `<`, `>`, Enter, Space, and Tab) SHALL do nothing in that zone until the view has been gone from the screen for half a second. They SHALL work as usual after that, and at once when the user closed the view.

#### Scenario: A key meant for the image
- **WHEN** a permission request closes the view during a turn, and the user presses escape a moment later
- **THEN** nothing happens: the turn goes on, and the request still waits
- **AND** escape pressed again half a second later cancels the turn, as it does without a view

### Requirement: Moving between sent images
In the image view, the previous and next buttons, the left and right arrow keys, and `<` and `>` SHALL move through the images sent in the shown conversation that the zone holds, oldest first, whichever send they came in. At either end the button for going further SHALL be disabled and its keys SHALL do nothing.

#### Scenario: Across two sends
- **WHEN** an agent sent `a.png`, then later `b.png`, and the user opens `a.png` and presses the right arrow
- **THEN** the view shows `b.png`

#### Scenario: At the end
- **WHEN** the view shows the newest sent image and the user presses `>`
- **THEN** the view still shows it, and the next button is disabled

#### Scenario: Another image arrives
- **WHEN** the view shows image 2 of 2 and the agent sends another
- **THEN** the view still shows the same image, now 2 of 3, and the next button works

### Requirement: The original, or a download of what was sent
For an agent on the machine Brindle runs on, the file shown SHALL be the original while its size and modification time are those it had when sent. Otherwise, and always for a remote's agent, Brindle SHALL download the copy the server keeps and show that. A download already there SHALL be shown again and never overwritten. An original that changed, with no copy kept, SHALL be shown as it is, its row saying that it has changed since.

#### Scenario: From a remote
- **WHEN** an agent on a remote sent `report.pdf`, and the user presses its link
- **THEN** the row shows the download's progress, and then the user's own file manager shows `report.pdf` selected, holding the bytes that were sent

#### Scenario: The original changed
- **WHEN** a local agent sent `/p/build.log`, wrote more to it, and the user presses its link
- **THEN** a download holding the bytes that were sent is shown, not `/p/build.log`

#### Scenario: Too large to keep
- **WHEN** a local agent sent a 2 GiB file that is unchanged, and the user presses its row
- **THEN** the file manager shows the original

#### Scenario: Pressed again
- **WHEN** a remote's file was downloaded, Brindle was restarted, and the user presses its link again
- **THEN** the same download is shown, and nothing is fetched

### Requirement: Where downloads go
Downloads SHALL go in `.brindle/sessions` in the home directory on the machine Brindle runs on, or the directory `BRINDLE_SESSIONS_DIR` names, readable by the user alone, in a folder for the session and in it one for each send. A download SHALL have the sent file's name, made safe, and SHALL NOT be executable. On Windows one from a remote SHALL be marked as from another computer. A download that fails, or whose zone closes before all of it came, SHALL leave no file under that name.

#### Scenario: Two sends of one name
- **WHEN** a remote's agent sent `chart.csv` twice, and the user presses both links
- **THEN** each is shown in a folder of its own, under the name `chart.csv`

#### Scenario: One name twice in a send
- **WHEN** one send holds `/a/log.txt` and `/b/log.txt` from a remote, and the user presses both links
- **THEN** both are in the send's folder, the second as `log (2).txt`

#### Scenario: A hostile name
- **WHEN** a file sent from a remote is named `../../.bashrc`
- **THEN** its download is in the send's folder under a name with no separator and no leading dot

#### Scenario: The connection is lost
- **WHEN** the connection to the remote is lost while a file is downloaded
- **THEN** its row says the download failed and why, nothing is left under its name, and a new press tries again

### Requirement: Files that Explorer reads are saved as text
A download whose name, without regard to case and after trailing dots and spaces are gone, ends in `.lnk`, `.url`, `.scf`, `.library-ms`, `.searchConnector-ms`, `.search-ms`, `.website`, `.theme`, `.themepack`, `.deskthemepack`, `.mapimail`, `.appcontent-ms` or another extension of a file that Explorer reads when it only shows it, or is `desktop.ini`, SHALL have `.txt` added to its name on every platform. Its row SHALL say the name it was saved under.

#### Scenario: A shortcut
- **WHEN** a remote's agent sends `Report.LNK` and `desktop.ini`, and the user presses both links
- **THEN** they are saved as `Report.LNK.txt` and `desktop.ini.txt`, and each row says `saved as` that name

#### Scenario: A long name
- **WHEN** the name is already at the longest a download may have
- **THEN** the stem is cut, and the extension and `.txt` stay

### Requirement: Downloads are swept
Brindle SHALL remove a session's downloads once none was written or shown for the days `[agent] attachments_keep_days` names, and never sooner than one day. All downloads together SHALL be kept to 1 GiB, the oldest sends going first. It SHALL sweep when it starts and daily while it runs, off the UI thread. A removed download SHALL be fetched again by the next press while the server keeps its copy.

#### Scenario: Old downloads
- **WHEN** Brindle starts with a keep time of 14 days, and a session's downloads were last shown 15 days ago
- **THEN** that session's folder is removed

#### Scenario: Keeping nothing
- **WHEN** the keep time is 0 and Brindle starts an hour after a download was shown
- **THEN** the download is still there

#### Scenario: Removed while a zone is open
- **WHEN** a second Brindle's sweep removed a download, and the user presses its link in a zone that is still open
- **THEN** the file is downloaded again and shown

### Requirement: Sent pictures are decoded within limits
Brindle SHALL decode a sent image off the UI thread, only as the type the server found, within fixed limits on its dimensions and memory, one image at a time in the whole app, and SHALL show the first frame of an animated one. An image that can't be decoded within them SHALL show an image icon and its name, and SHALL still offer Show in Folder. A zone SHALL keep a bounded amount of thumbnails, and only the open image at full size.

#### Scenario: Damaged bytes
- **WHEN** a sent PNG's bytes are cut short
- **THEN** its thumbnail is an image icon with its name, and the zone carries on

#### Scenario: Many images
- **WHEN** a conversation with 200 sent images is scrolled from end to end
- **THEN** the zone's thumbnails stay within their bound, and those scrolled back to are fetched again

### Requirement: The memory a sent picture takes
Decoding an image SHALL take at most 256 MiB beside its own bytes, the picture included, and scaling it down at most 128 MiB more. What it may take SHALL be worked out before it is decoded, from its header and its length, and never from its name. Lossless WebP data SHALL be counted as the most that its length can take, which leaves out more than about 340 KiB of it, whatever the image's dimensions.

#### Scenario: A large lossless WebP
- **WHEN** an agent sends a lossless WebP of 700 KiB
- **THEN** its thumbnail is an image icon with its name, its view says that it can't be drawn, and Show in Folder works

## MODIFIED Requirements

### Requirement: Opening an image in the conversation
In the conversation an image attachment SHALL show its name, type and size. A pointer press SHALL open a sheet, as for a text attachment, and fetch the image, showing how much has arrived, then the image, scaled whole into the sheet. When the server no longer keeps the image, or its bytes can't be drawn, the sheet SHALL say so. An agent zone SHALL hold only the image of the open attachment, and SHALL draw only images the user attached and images the agent sent to the user as files.

#### Scenario: Opened
- **WHEN** the user presses the attachment of an image they sent
- **THEN** a sheet shows the image arriving, then the image

#### Scenario: After a relaunch
- **WHEN** Brindle is quit and launched again, and the user opens the same attachment in the restored zone
- **THEN** the same image shows

#### Scenario: An agent's image is not drawn
- **WHEN** an agent's message holds a Markdown image
- **THEN** it is named, as before, and never fetched or drawn

### Requirement: Sent files in the conversation
Files an agent sent to the user SHALL show in the conversation where they were sent, outside any step group: a line saying how many of what were sent, the caption, a thumbnail with its name for each image, and for each other file a row with its name and its size. A file that can't be shown SHALL have a row with its name, and why on a line under it. While the files of a conversation loaded again are still being looked at, the entry SHALL say so with their names.

#### Scenario: Two files with a caption
- **WHEN** an agent sends `chart.png` and `report.pdf` with the caption `Before and after`
- **THEN** the conversation shows `Sent 2 files`, the caption, a thumbnail for `chart.png`, and a row for `report.pdf` with its name and size

#### Scenario: Three images
- **WHEN** an agent sends three PNG images
- **THEN** the conversation shows `Sent 3 images` and three thumbnails with their names

#### Scenario: Between steps
- **WHEN** an agent runs two commands, sends a file, and runs two more
- **THEN** the conversation shows a step group, the sent file, and another step group

#### Scenario: Sent while Brindle was closed
- **WHEN** an agent sends a file while no Brindle window is attached, and the user opens its zone later
- **THEN** the conversation shows the file where it was sent

#### Scenario: Gone after a reload
- **WHEN** a conversation is loaded again, and a file its agent sent is gone
- **THEN** the file's row shows its name, and the line under it says that the file isn't there

### Requirement: Showing a sent file in its folder
A sent file's row SHALL be a link, for a remote's agent too. Pressing it, or choosing Show in Folder in the image view, SHALL show the file selected in its folder in the system's file manager, or its folder alone where the file manager can't select. It SHALL NOT open the file, run it, or interpret its contents. The file's own row, and no other, or the image view SHALL show the progress until then, and why it failed when it did.

#### Scenario: A report on this machine
- **WHEN** a local agent sent `/p/report.pdf`, and the user presses its row
- **THEN** the file manager shows the folder `/p` with `report.pdf` selected

#### Scenario: A page
- **WHEN** the user presses the row of the sent file `report.html`
- **THEN** the file manager shows it, and no browser opens

#### Scenario: An image
- **WHEN** the image view shows `/p/chart.png`, sent by a local agent, and the user chooses Show in Folder
- **THEN** the file manager shows the folder `/p` with `chart.png` selected

#### Scenario: Gone since
- **WHEN** a local agent sent a file that was deleted afterwards, its copy is no longer kept, it was never downloaded, and the user presses its row
- **THEN** the row says the file is no longer kept, and no file manager opens

#### Scenario: Another conversation's file
- **WHEN** entry 2 of the main conversation says that its file is no longer kept, and the user opens a subagent whose entry 2 is a file that is there, or starts a new conversation
- **THEN** no row there says that its file is no longer kept

#### Scenario: A program named for tests
- **WHEN** `BRINDLE_FOLDER_OPENER` names a program, and the user presses the row of `/p/report.pdf`
- **THEN** that program is run with `/p/report.pdf` as its one argument, and `BRINDLE_LINK_OPENER` isn't used

### Requirement: Showing a sent file from the keyboard
The `agent_show_sent_file` action SHALL list the files of the conversation shown whose rows are links, a remote's too, and its images, the newest entry's first, each file once, by its name and its path. Choosing one SHALL do what a press on its row does, and when the file can't be shown the window's notice line SHALL say why as well as the row. The command palette SHALL list the action as Show Sent File in Folder… only while there is such a file. A sent file's row SHALL NOT be a focus stop.

#### Scenario: One of several
- **WHEN** a local agent sent `/p/a.png` and `/p/b.png` together and `/p/c.png` later, and the user runs Show Sent File in Folder…
- **THEN** the list has `c.png`, `a.png`, and `b.png`, each with its path, and choosing `b.png` shows it in its folder

#### Scenario: Gone, and out of view
- **WHEN** the user chooses a file from the list that has been deleted, and whose copy is no longer kept
- **THEN** the notice line names the file and says that it is no longer kept, and so does its row

#### Scenario: Nothing leads anywhere
- **WHEN** the conversation shown has no sent file, or only ones that can't be shown
- **THEN** the command palette doesn't list Show Sent File in Folder…

### Requirement: Where a remote's sent file is
For an agent on a remote, a sent file's row SHALL name the remote and the file's path there on a line under the file's name, written as the zone writes directories of that remote. Once the file was downloaded, the row's tooltip SHALL name the download's path.

#### Scenario: On a remote
- **WHEN** the home directory on `A8` is `/home/u`, and an agent there sent `/home/u/out/report.pdf`
- **THEN** its row reads `report.pdf`, whole, with its size, and `A8:~/out/report.pdf` under it
