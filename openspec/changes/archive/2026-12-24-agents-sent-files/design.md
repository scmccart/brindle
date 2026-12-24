# Design

## Context

See proposal.md for why. What the code does today, and what `agents-mcp-server` adds before this change starts:

- **The entry.** `Entry::Sent { caption, files }` lists each file with its name, its path as the agent gave it, and its `Original` (the real path, length, and modification time), or why it can't be shown. A live entry is added complete, before the agent gets its answer. A replayed one is added as `Looking` and completed by `Event::SentLooked`.
- **The worker.** `server/core/sent_files.rs` resolves a path and follows it with `follow_links`, one name at a time from directory handles, each link's target judged first. It gives the file open for reading, and reads nothing. The pure `core/looks.rs` says when a look runs: two hold a place, each for 2 s, one that goes on is only counted (8 at most), and a call is answered after 10 s with what was found. A stuck thread therefore holds up its own session alone.
- **In the zone,** a row for each file. A local agent's row shows the file in its folder through `links::show_in_folder`. A remote's has the host and path on a line under it, and is no link. `Show Sent File in Folder…` lists the files whose rows are links. What a press found is kept by conversation, entry, and place (`SentNotes`).
- **Kept attachments.** An agent session has a store on the agent's host, `<attachments directory>/<YYYYMMDD-16 hex>`, bounded by `STORE_LIMIT` (64 MiB). `AGENT_READ_ATTACHMENT` reads one in pieces, answered by `ATTACHMENT`. The decisions are pure (`server/core/attachments.rs`); `kept.rs` is the shell. A sweep removes the stores whose `expires` marker is past, never a session's of this core. One with no marker goes 14 days after its last write.
- **The store is named to the agent** in `additionalDirectories` when the agent offers them. Whatever is in it, the agent may read.
- **The zone** opens one sheet at a time (`model/sheet.rs`), and draws only images the user attached, decoded by `gpui::Image` with no bound of Brindle's on dimensions. An open sheet takes the keys when it is pressed from another zone (#333).

## Goals / Non-Goals

**Goals:**
- A conversation that still shows what was sent after the file changes, moves, or goes, and after a reattach or a core restart.
- Nothing an agent sends can make Brindle run, fetch, or decode something unbounded.
- Any sent file is one press from the user's own file manager, wherever the agent runs.

**Non-Goals:**
- Any source of sent files but Brindle's `send_files`.
- Previewing, opening, editing, dragging, or sharing sent files that aren't images.
- Animation: a GIF or WebP shows its first frame.
- Changing how the user's own attachments are kept or drawn.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| `SentCopy`, `Picture`, `StoreName`, `SentId`, limits, `image_size` | pure | `transcript/src/sent.rs`, `transcript/src/picture.rs` |
| What a copy becomes, and what the agent is told of it | pure | `server/core/sent.rs` |
| The room copies have, what is evicted or removed, which entry is copied next | pure | `server/core/copies.rs`, new |
| When a file is looked at and copied, and for how long | pure | `server/core/looks.rs` |
| Copying, removing, and listing | shell, on threads | `server/core/sent_files.rs`, `sent_copies.rs`, new |
| Reading | shell | `server/core/kept.rs` |
| Image order, view state, which copy is read next, each file's showing state | GPUI-free model | `src/agent/model/sent.rs` |
| The thumbnails wanted and kept, how a copy's pieces come, the open image | pure | `src/agent/model/pictures.rs` |
| Decoding and scaling, within limits | slow, for the background executor | `src/agent/pictures.rs` |
| Doing what the model asks, off the UI thread | shell | `src/agent/sent.rs` |
| Original or download, safe names, where a download goes, what a sweep removes | pure | `src/agent/model/downloads.rs` |
| Writing downloads, and sweeping them | seam (permissions, Windows' mark) | `src/downloads.rs`, new |
| Tile and image view | components | `ui/src/components/` |

`src/downloads.rs` joins the `ports R4` table, `SEAMS`, and Band 6. `src/agent/model/downloads.rs`, `server/core/copies.rs`, and `transcript/src/picture.rs` join `fcis`'s "Whole pure modules" table and `PURE_MODULES`.

## Decisions

### 1. What the entry says of a copy

```
SentState = There { original: Original, copy: SentCopy } | NotShown { why }
SentCopy  = Kept { store: StoreName, id: SentId, picture: Option<Picture> } | NotKept { why: NotKept }
Picture   { kind: ImageType, width, height }
NotKept   = TooLarge | NoRoom | TooSlow | Failed | Gone
```

`SentId` is not `AttachmentId`, since each store counts its own files. A `Picture` with no pixels, or more than the limit, can't be made or read.

A file can be there and have no copy: a 2 GiB file is still a link to the original for a local agent. An image without dimensions can't be represented, nor a picture without a copy.

`StoreName` is the name of the session's sent store (`YYYYMMDD-16 hex`), parsed as exactly that form, so a client may use it as a directory name whatever server sent it. Session ids can't serve: they are small numbers that a new holder uses again.

An entry made before this change has no `copy`, and reads as `NotKept { Gone }`, "no longer kept", which is what is true of it. A copy that goes from the store afterwards is found when it is read, as for attachments, so no event changes the entry.

### 2. Sent files have a store of their own, for the session's life

They go in a second store under the same attachments directory, named by the same rule, so its privacy checks and sweep apply.

It must not be the session's attachment store. That one is named to the agent as a directory it may read, so copying a file there could hand the agent a file its own rules deny. The sent store is never in `additionalDirectories`. A separate budget also stops sent files from using up the room for the user's own attachments.

**It goes when the session ends.** Attachments stay 14 days, since a link the agent was given may still lead to one. Nothing leads to a sent copy but its entry, and the entry is in the session's log. A conversation loaded again has a new log and copies its files again. So the store's `expires` marker is written as already past when the store is made: the end removes it, and after a crash or a reboot the next sweep does, since no live session has it. Keeping copies longer would use up to 256 MiB for each session of two weeks and serve nobody.

**A marker that is already past is safe only from the core that wrote it.** Another core can sweep the same attachments directory: one with another server directory, or one on another machine that has the same home. It doesn't know this one's sessions, and would remove their copies. So the marker also names its owner, a digest of the host's name and the server directory. The owner's sweep removes the store. To any other core, an older one included, the store has no marker it can use, so it goes 14 days after its last write. A core sweeps its own only once every holder it found at its start is adopted, since a holder that is slow to answer still has sessions.

Reading a copy from an earlier session's store, so that a loaded conversation shows files as they were sent, was considered. The replay names no store, so the tool's answer would have to carry a reference through the agent's own transcript. That is not worth it for files that mostly are still there.

### 3. Copying

The worker that looks at a call's files copies each one from the handle it has open, so what was looked at is what is copied:

1. Read the first piece, at most 1 MiB, and decide the type from it: `image_type` for PNG, JPEG, GIF, and WebP, then `image_size` over the header. An image whose dimensions can't be read, or over 50 megapixels, is a file with no picture, as is everything else. A file that isn't copied is read this far too, so that the agent can be told of an image.
2. Refuse a length over the limit. Copy at most that length to a temporary name, then rename. A file that ends early or grew is copied as far as the length read. One that is written to during the copy may be kept half old and half new, as with any copy.

SVG, HTML, PDF, and every other type are never decoded, and nothing is decoded on this side.

**The time for a call** grows from 10 s to 30 s, checked between pieces of 1 MiB. The files are still looked for within 10 s in all, copying apart, so a path that is stuck is answered as soon as before. A file not copied by then is `TooSlow`: still listed, still a link for a local agent. A call waits 20 s at most for one before it. The MCP server waits 40 s for the core's answer and 75 s with a repeat. The live check saw calls of 45 s end well with Claude and Codex; only a core that goes in the middle of a call takes longer. `process R8` gets the new bounds.

**The order.** A session copies one entry at a time, so it now has one thread and not two. It takes ten sessions whose every path is stuck to stop all looks, where it took eight. A live call's entry is the newest. The files of a conversation loaded again are looked at once its load is over, the newest entry first, since the user sees the end of it first. Whatever is kept by then is newer than the entry being copied, so an entry never removes a copy: it takes the room that is left.

**Nothing slow is on the core's loop.** Copies are written, removed, and listed by threads. One thread does all removing and listing, in order. When a session ends during a copy, the copy is told to stop, and the store goes after it.

### 4. Limits

| Limit | Value |
| --- | --- |
| Files in one send | 20 (`agents-mcp-server`) |
| One file | 50 MiB |
| A session's sent files | 256 MiB; a send that needs room removes the copies of older sends first, the oldest first, and never those of a newer one |
| All sessions of a core | 4 GiB; a session past it finds no room, and never takes another's |
| Dimensions | 50 megapixels |
| Copies at once in the core | 2 start; one that takes over 2 s gives its place to the next and goes on, as a look does (10 threads at most) |

A send that is over 256 MiB by itself keeps its files in order until the room is used up; the rest are `NoRoom`. A file that wouldn't fit even with every older copy gone removes none.

The 4 GiB are sixteen full sessions. What a look may still write is counted from its start, and a copy until it is gone from the disk. So the bound holds whatever the threads do, and ten stuck looks leave room for the others.

An entry trimmed from the log, cleared, or cut by a rewind takes its copies with it.

**The same file sent twice** is copied twice. The second may differ, and sharing one copy between two entries would need a count of its users for a case the bound already covers.

### 5. Reading over the connection

`AGENT_READ_ATTACHMENT` gets `store: KeptStore` (`Attachments`, `Sent`), left out for attachments. The `ATTACHMENT` answer names its request, so it is unchanged. This is additive within client protocol 4 (`process R5`). The transcript `client-agent-sent-files` pins the entry and both reads; the existing `client-agent` transcripts stay byte for byte.

**What a read can reach.** The client gives a number, and the server reads the file of that number in the session's own store, and only when an entry of that session's log names it. The file is opened without following a link or waiting on a pipe, and one that is no regular file, or longer than a copy can be, is no longer kept. The agent runs as the same user and could put anything there.

A remote needs nothing more: its server is the one with the files, and the relay carries the answers. Reads are pulled a piece at a time, so a large image can't fill the client's queue (`process R9`).

### 6. What the agent is told

The description's second sentence becomes "Images appear as pictures; each other file appears as a link that shows it in the user's file manager." The answer stays one line a file, and says when an image isn't a picture: `Shown: map.png (as a link: over 50 MiB)`. The other reasons are over 50 megapixels, dimensions that can't be read, no room, too slow, and a copy that failed. An agent that wanted a picture shown can then make a smaller one.

### 7. The zone

- **Thumbnails.** The model asks for images one at a time, only those near the visible rows, the open view's image first. The scroller tells only when other items are in view, so the zone looks again after each splice and when another conversation shows; a read that the link refused is tried again only when the view moves, or an agent's text would try it many times a second. A background task decodes with `image`'s limits (dimensions and 256 MiB of memory), scales to at most 264 px, and drops the original. `image`'s own limits don't count what every decoder holds, so Brindle works that out from the file's bytes first: a JPEG in several scans holds all of its coefficients, a WebP's data may say it is larger than its canvas, and lossless WebP data says code tables that are built whatever the picture's size: up to 96 bytes for each bit of data (worked out from the decoder in `pictures.rs`, and measured: 672 KB took 440 MB). Only the length bounds those, so a lossless WebP is counted at 768 bytes a byte, and one of more than about 340 KiB is an icon. A bound on the length alone, 1 MiB, would let one take about 550 MiB. One picture is decoded at a time in the whole app; a zone waits for its turn in a task of its own, not on a thread, and leaves the line when the picture isn't wanted any more. The zone keeps at most 32 MiB of thumbnails, the least recently shown going first; those in view never make room for each other, so a view with more than fit settles. A photo that its camera marked as lying on its side is stood up, as attachments are, inside the place its header gave it.
- **The image view** is one state: `Closed`, or `Open { entry, file, picture: Loading { got, total } | Decoding | Shown | Failed(why) }`. That it is open is a variant of `ZoneSheet`. It holds only the open image, at most 4,096 px on an edge, which every graphics card takes as one texture.
- **Previous and next** go through every sent image in the shown conversation that the zone holds, oldest first, and stop at the ends. Going only through one send would leave most images without a neighbour, since agents mostly send one file at a time.
- **Closing.** Escape, the close button, or a press outside the image. Focus returns to where it was. A press in the view from another zone gives it the keys, as for a sheet.
- **A permission request or a question that arrives while the view is open** must not stay hidden under it: the view covers the zone's conversation, where the request is drawn, and the person is looking at a picture and may hear nothing. The view closes when one becomes pending in what its zone shows (the conversation's own, a subagent's that the main conversation shows, or the shown subagent's, one question of the model, `asking`, answered after the event that brought it is applied), its focus going back to where it was and never to a request's button, and the request guard counts the buttons as placed only from when the view is gone, and the request is shown as always, with the same attention and notification as without a view. A request that waited when the view opened doesn't close it: the person chose to look, perhaps at the picture the request is about. The model keeps which ones waited, and one that isn't among them closes the view. This is the one case where Brindle closes the view; an assistant's reply or a tool call that needs no answer doesn't. A decision of this change's own, for the user's review.
- **A key meant for the picture** reaches the prompt once a request has closed the view, and Escape, which closes the view, stops the turn there. The person can't have seen the change yet, which is what the moved-request guard is about for clicks, so the same half second applies (`HOLD`), counted from the first frame drawn without the view (`ViewGone`, a value with the time as an argument). Until then the view's own keys, Enter and Space, which press its buttons, and Tab, which goes round them, do nothing in that zone; a letter is typed, since it was never the picture's. The zone takes them before any binding or text input does (`App::intercept_keystrokes`). A view that the person closed holds nothing back.
- **From the keyboard,** `Open Sent Image` opens the newest picture, with no list, since the arrows reach every other one. `Show Sent File in Folder…` can't do it: it lists pictures too, and choosing one shows its folder.
- **Where a picture is from** is the tooltip of its tile and of the view's name, and the tile's accessible description: its whole name, then `A8:~/out/chart.png` or the local path, then what a press came to. A row has lines for these; a tile has none.
- **The view and the zone's sheet exclude each other**, so one overlay is open at a time (`types R1`). A file that isn't an image opens neither. A clear, a rewind, or a trim that drops the open image's entry closes the view.
- **Failures** of the picture show in place: `No longer kept`, `Can't be drawn`, or the server's reason. **Show in Folder** stays, since the original may still be there.

### 8. Showing a file in its folder

A press on a link, or Show in Folder in the image view, does one thing: it shows a file selected in the system's file manager, through `links::show_in_folder`. Nothing is opened or run.

**Which file.** A pure function chooses from the zone's host and what a background task found at the original's path:

- **The original**, when the agent runs on this machine and that path is a regular file whose length and modification time are those in the entry. That costs one `symlink_metadata` a press. An edit that keeps both goes unnoticed, and then the user sees the newer file at its own path, which is harmless. This also serves a file too large to copy, and one whose copy has gone.
- **A download of the kept copy** otherwise: always for a remote, and here when the original changed, moved, or went.
- **The original as it is now**, when it changed and no copy was kept: its row says that the file has changed since it was sent.

**Where downloads go:**

```
<sessions>/<store name>/<send>/<file name>
```

- `<sessions>` is on the machine Brindle's window runs on: `~/.brindle/sessions` (`%USERPROFILE%\.brindle\sessions` on Windows), the user's choice of 2026-12-22 over the cache directory, since people open it. `BRINDLE_SESSIONS_DIR` names another; the e2e harness sets it for every case, as it does `BRINDLE_CACHE_DIR`, so a run never touches the real one. The terminal server's stores stay where they are.
- `<store name>` is the session's folder, the same name the host's store has.
- `<send>` is the lowest file id in the send. Ids are never used again in a session, so names are the same after a restart, and two sends of `chart.png` don't meet.
- `<file name>` is the sent name made safe by one rule on every platform: the last component by either separator; control characters, bidirectional overrides, and `<>:"/\|?*` replaced; a leading dot replaced, as a file manager would hide it; trailing dots and spaces removed; a leading dash replaced too, as an option of a program given the name; hidden characters replaced, the joiners of emoji included; a Windows device name prefixed; at most 160 bytes, keeping the extension, so that the path in a Windows home fits the 260 characters that Explorer takes. Two names in one send that are then equal, ignoring case, get ` (2)`, worked out from the whole entry, so it is always the same.
- **A file Explorer reads by showing it** gets `.txt` added to its name, on every platform (the user's default of 2026-12-23, which a setting may change later). Showing a shortcut or a search connector in a folder makes Explorer read it, to find its icon, its target or its thumbnail, and that has been a way to run code or to leak credentials before anything is opened (MS05-049 and MS10-046 for shortcuts, MS03-027 for `desktop.ini`; the `.library-ms` and `.searchConnector-ms` formats name a location Explorer then queries). The names, compared without case after trailing dots and spaces are gone: `desktop.ini`, and a name with a stem ending in `.lnk`, `.url`, `.scf`, `.library-ms`, `.searchConnector-ms`, `.search-ms`, `.website`, `.theme` or `.themepack` (the user's list), and, from Microsoft's own lists of what Outlook blocks and what shortcuts also appear as, `.pif`, `.shb`, `.shs`, `.xnk`, `.settingcontent-ms`, `.appref-ms`, `.desklink`, `.mydocs`, `.zfsendtotarget` and, added after the review, `.mapimail`, `.deskthemepack` and `.appcontent-ms`. Access's shortcuts are left out. No list by Microsoft says what Explorer reads by showing it, so this one can't be proven complete. `a.lnk` is saved as `a.lnk.txt`, and the `.txt` counts toward the 160 bytes, so a long name gives up its stem, never the `.txt` or the extension before it. The rule looks at the name as it will be written, after the cut, the dots and spaces the cut leaves, and the ` (2)`, since each of those changes what a name ends in (a cut can leave `….lnk` of a name that ended in more); if it matches, the name is cut again with room for `.txt`. The name type makes only names that pass every rule, checked on the finished value in one place, and a value that fails them is `file` and the number in place of it. The row says `saved as a.lnk.txt`, since the name is not the one that was sent; its tip, the path, says where. The sent name keeps its place in the zone's entry and the agent's transcript, and the original of a local agent's file is not renamed: only a download is.

**Writing.** The zone asks Brindle's `src/downloads.rs`, which makes the directories (readable by the user alone, and refused if one is a link), streams the pieces to a temporary name in the send's folder, and renames it. A complete file is the only thing that ever has the final name, so a second press, another window, or a second Brindle reuses what is there. It is never overwritten, even if the user has edited it. When two write at once, both have the same bytes, and a rename that fails because the file is now there counts as done.

A download is made without execute permission. On Windows, one from a remote gets a `Zone.Identifier` stream with `ZoneId=3`, so opening it warns as a file from the internet does. A volume that can't hold the stream leaves a log line.

**Progress and failure.** A zone downloads one file at a time, ahead of thumbnails. The link's row, or the image view, shows how much has arrived, then a failure and its reason, and a new press tries again. A second press while it runs does nothing. Closing the zone stops it, unless its last piece is being written, which then ends as a whole file in the record, and a temporary file left by a crash goes with its folder.

**Sweeping.** Brindle sweeps in the background when it starts and once a day, since the terminal server has no part on this machine for a remote's session:

- A session's folder goes when nothing in it was written or shown for `[agent] attachments_keep_days`, and never sooner than a day, so 0 doesn't take a file away from under the user. A small record in the session's folder, `brindle-downloads`, outside the folder the user sees, has a line for each download made there, and each show renews its time.
- All downloads together keep to 1 GiB. The least recently written sends go first, and never one that was written within the hour, so that none is taken that this or another Brindle is downloading.
- Only the files that the record names go, and the temporary ones, and then the folders that are empty. A file that the user put there stays, with its folder. No link is followed, and what was used since the sweep looked is left.

The sweep doesn't ask whether a session still lives or another window shows it. Nothing depends on a download: the next press makes it again while the host keeps its copy. On Windows a file open in a program can't be removed, and stays for the next sweep.

### 9. Naming `image` in the app

The app names the `image` crate directly at the version in the lockfile, with no new features, as it does `resvg`. Decoding through `gpui::Image` gives Brindle no way to set limits or to keep only a scaled picture. The app has no closed dependency list (`ports R3` covers the crates below it).

### 10. What restarts and moves do

- **Core restart or upgrade:** entries are in the session's checkpoint, and copies are on disk. A live call whose copies were cut short is sent again by the tool process, and a `Looking` entry starts again. The temporary file is removed when the store is adopted. A copy's number says how old its send is, and a `Looking` entry gets its numbers when it is started, so after a restart in the middle of a reload the entries still to be copied count as newer than the ones that were. A later send that needs room may then remove a newer file of that reload before an older one.
- **Brindle crash:** nothing is lost. The zone reads again, finished downloads are found by their names, and an unfinished one starts over at the next press.
- **Clear and rewind:** the copies of the entries cut go. A clear keeps the session's store name. Downloads stay until the sweep.
- **Fork, a conversation loaded again, a restore after a reboot:** a new session with a store of its own. The files are copied as they are then. A download made before is under the old session's name, so a press makes a new one.
- **Holder:** unchanged (`process R1`).
- **An older core or client:** protocol 4 is amended in place by the user's decision as its only consumer. An older terminal server on a remote that has `agents-mcp-server` sends entries without copies: their rows say "no longer kept" when pressed. One from before both changes has no tool.

## Design system

| Part | Follows | Differences |
| --- | --- | --- |
| Thumbnail tile: a picture over a name | Attachment, https://ui.shadcn.com/docs/components | approved gap: a 132 px tile with the picture on top, from the mockup approved on 2026-12-22 |
| A file's link, with its progress or failure in its description | Attachment, `sm`, with `on_press`, and its uploading and error states | none |
| Image view | Dialog, https://ui.shadcn.com/docs/components/dialog | approved gap: it fills the zone and not the window, from the same mockup |
| Show in Folder | Button, https://ui.shadcn.com/docs/components/button | none; it takes the place of the mockup's Save As… and Copy Path |
| Previous and next | Carousel's previous and next buttons, https://ui.shadcn.com/docs/components/carousel | constraint: no sliding (gpui can't transform a `div`) |
| Loading | Progress, Skeleton | none |

The two gaps take the next free ids in `ui/README.md` when they are built (G38 is the last one taken by a plan today).

## Risks / Trade-offs

- [An agent acting on a prompt injection sends a file the user didn't expect, a private key included] → The user's approval covers any file they can read. Here that adds a second copy on the agent's host, readable by the user alone and gone with the session, and one on the user's machine only when they press the file. An image is also drawn without a press, within the limits. Nothing leaves the user's machines.
- [An agent held back only by a rule about paths could look for the copy under Brindle's attachments directory and read it there] → The store is never named to it, and lasts as long as the session. Such a rule doesn't stop the agent's own shell either. A sandbox that hides the user's other files hides this directory too. The README says so.
- [Thumbnails over a slow remote use the link] → One read at a time, visible rows only.
- [Disk use of up to 256 MiB for each live session on a host] → It goes with the session, and the oldest copies go first.
- [A reload shows a file as it is now, not as it was sent] → Only for a conversation the server had no log of. The README says so.
- [On Linux `~/.brindle` is a hidden directory, which a snap program, such as Ubuntu's Firefox, may not read] → The file manager shows and selects the file, but such a program may fail to open it there, and the user copies it out first. The README says so.
- [A download the user edits is removed with its folder] → Editing it counts as use, and the README says to move a file worth keeping.

## Migration Plan

No data to move. Rolling back leaves stores that the sweep removes, and downloads that the user may delete.

## Spec notes

"Sent files in the conversation", "Showing a sent file in its folder", "Showing a sent file from the keyboard", and "Where a remote's sent file is" come from `agents-mcp-server`. They were compared with the main specs on 2026-12-23, once it was archived (task 1.1), and differ from them only in what this change adds.

## Decisions by the user

Answered on 2026-12-22:

1. **One source.** "Why are we varying support for Claude with the files? I'd rather have the single mcp approach." So nothing here knows of a tool: the entry comes from `agents-mcp-server`.
2. **What a sent file that isn't an image does:** "For now, non-images should be a link that opens the folder they are in with them selected." So there is no preview, no Save As…, and no Copy Path. "For now" leaves room for more later.
3. **What the link does for a remote's file:** "Hmm, do we keep a folder for the each session? I'm thinking we download them under there." The host keeps one, and decision 8 makes its counterpart on the user's machine. The folder for each send, the 1 GiB bound, and the sweep are this design's.
4. **Escape closes the image view**, with the mockup's approval.

Taken as recommended, without asking:

5. **The image view's Show in Folder** in place of the mockup's Save As… and Copy Path follows from answer 2.
6. **Copies on the host go with the session** (decision 2), where the first plan kept them 14 days.

Added when the work started, on 2026-12-23, as defaults that the user can change:

7. **All sessions of a host keep at most 4 GiB** (decision 4). The plan had no bound over sessions.
8. **`Show Sent File in Folder…` lists a remote's files too**, since their rows become links.

Added after the review of 2026-12-23, as defaults that the user can change:

9. **A lossless WebP of more than about 340 KiB is an icon** (decision 7), so that the bound of 256 MiB holds for it.
10. **A picture opens while a request waits**, and only a request that comes after closes it (decision 7).
11. **Three more kinds of files get `.txt`:** `.deskthemepack`, `.mapimail` and `.appcontent-ms` (decision 8).
