# Design

## Context

See proposal.md for why. What the code does today, and what `agents-mcp-server` adds before this change starts:

- **The entry.** `Entry::Sent { caption, files }` lists each file with its name, its path as the agent gave it, and its `Original` (the real path, length, and modification time), or why it can't be shown. A live entry is added complete, before the agent gets its answer. A replayed one is added as `Looking` and completed by `Event::SentLooked`.
- **The worker.** `server/core/sent_files.rs` resolves a path, follows its links with each target checked first, opens it with `open_regular`, and reads nothing. Two run at once at most.
- **In the zone,** a row for each file. A local agent's row shows the file in its folder through `links::show_in_folder`. A remote's names the host and path, and is no link.
- **Kept attachments.** An agent session has a store on the agent's host, `<attachments directory>/<YYYYMMDD-16 hex>`, bounded by `STORE_LIMIT` (64 MiB). `AGENT_READ_ATTACHMENT` reads one in pieces, answered by `ATTACHMENT`. The decisions are pure (`server/core/attachments.rs`); `kept.rs` is the shell. A sweep removes the stores whose `expires` marker is past, never a live session's.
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
| `Copy`, `Picture`, `StoreName`, limits, `image_size` | pure | `transcript/src/sent.rs` |
| What is evicted, what a copy becomes, which entry is copied next | pure | `server/core/sent.rs` |
| Copying and reading | shell, on a worker | `server/core/sent_files.rs`, `kept.rs` |
| Image order, view state, read queue, each file's showing state | GPUI-free model | `src/agent/model/sent.rs` |
| Original or download, safe names, where a download goes, what a sweep removes | pure | `src/agent/model/downloads.rs` |
| Writing downloads, and sweeping them | seam (permissions, Windows' mark) | `src/downloads.rs`, new |
| Tile and image view | components | `ui/src/components/` |

`src/downloads.rs` joins the `ports R4` table, `SEAMS`, and Band 6. `src/agent/model/downloads.rs` joins `fcis`'s "Whole pure modules" table and `PURE_MODULES`.

## Decisions

### 1. What the entry says of a copy

```
SentState = There { original: Original, copy: Copy } | NotShown { why }
Copy      = Kept { store: StoreName, id, picture: Option<Picture> } | NotKept { why: NotKept }
Picture   { kind: ImageType, width, height }
NotKept   = TooLarge | NoRoom | TooSlow | Failed | Gone
```

A file can be there and have no copy: a 2 GiB file is still a link to the original for a local agent. An image without dimensions can't be represented, nor a picture without a copy.

`StoreName` is the name of the session's sent store (`YYYYMMDD-16 hex`), parsed as exactly that form, so a client may use it as a directory name whatever server sent it. Session ids can't serve: they are small numbers that a new holder uses again.

An entry made before this change has no `copy`, and reads as `NotKept { Gone }`, "no longer kept", which is what is true of it. A copy that goes from the store afterwards is found when it is read, as for attachments, so no event changes the entry.

### 2. Sent files have a store of their own, for the session's life

They go in a second store under the same attachments directory, named by the same rule, so its privacy checks and sweep apply.

It must not be the session's attachment store. That one is named to the agent as a directory it may read, so copying a file there could hand the agent a file its own rules deny. The sent store is never in `additionalDirectories`. A separate budget also stops sent files from using up the room for the user's own attachments.

**It goes when the session ends.** Attachments stay 14 days, since a link the agent was given may still lead to one. Nothing leads to a sent copy but its entry, and the entry is in the session's log. A conversation loaded again has a new log and copies its files again. So the store's `expires` marker is written as already past when the store is made: the end removes it, and after a crash or a reboot the next sweep does, since no live session has it. Keeping copies longer would use up to 256 MiB for each session of two weeks and serve nobody.

Reading a copy from an earlier session's store, so that a loaded conversation shows files as they were sent, was considered. The replay names no store, so the tool's answer would have to carry a reference through the agent's own transcript. That is not worth it for files that mostly are still there.

### 3. Copying

The worker that looks at a call's files copies each one from the handle it has open, so what was looked at is what is copied:

1. Refuse a length over the limit. Copy at most that length to a temporary name, then rename. A file that ends early or grew is copied as far as the length read.
2. Decide the type from the bytes: `image_type` for PNG, JPEG, GIF, and WebP, then `image_size` over the header. An image whose dimensions can't be read, or over 50 megapixels, is a file with no picture, as is everything else.

SVG, HTML, PDF, and every other type are never decoded.

**The time for a call** grows from 10 s to 30 s, checked between pieces of 1 MiB. A file not copied by then is `TooSlow`: still listed, still a link for a local agent. So the agent's wait stays well under the timeouts the live check saw. `process R8` gets the new bounds.

**The order.** A session copies one entry at a time. A live call's entry is the newest. Of a replay's `Looking` entries the newest is copied first, since the user sees the end of a loaded conversation first.

### 4. Limits

| Limit | Value |
| --- | --- |
| Files in one send | 20 (`agents-mcp-server`) |
| One file | 50 MiB |
| A session's sent files | 256 MiB; a send that needs room removes the copies of older sends first, the oldest first, and never those of a newer one |
| Dimensions | 50 megapixels |
| Copies at once in the core | 2 |

A send that is over 256 MiB by itself keeps its files in order until the room is used up; the rest are `NoRoom`.

An entry trimmed from the log, cleared, or cut by a rewind takes its copies with it.

**The same file sent twice** is copied twice. The second may differ, and sharing one copy between two entries would need a count of its users for a case the bound already covers.

### 5. Reading over the connection

`AGENT_READ_ATTACHMENT` gets `store: KeptStore` (`Attachments`, `Sent`), left out for attachments. The `ATTACHMENT` answer names its request, so it is unchanged. This is additive within client protocol 4 (`process R5`). The transcript `client-agent-sent-files` pins the entry and both reads; the existing `client-agent` transcripts stay byte for byte.

A remote needs nothing more: its server is the one with the files, and the relay carries the answers. Reads are pulled a piece at a time, so a large image can't fill the client's queue (`process R9`).

### 6. What the agent is told

The description's second sentence becomes "Images appear as pictures; each other file appears as a link that shows it in the user's file manager." The answer stays one line a file, and says when an image isn't a picture: `Shown: map.png (as a link: over 50 MiB)`. An agent that wanted a picture shown can then make a smaller one.

### 7. The zone

- **Thumbnails.** The model asks for images one at a time, only those near the visible rows, the open view's image first. A background task decodes with `image`'s limits (dimensions and 256 MiB of memory), scales to at most 264 px, and drops the original. The zone keeps at most 32 MiB of thumbnails, the least recently shown going first.
- **The image view** is one state: `Closed`, or `Open { entry, file, picture: Loading { got, total } | Shown | Failed(why) }`. It holds only the open image.
- **Previous and next** go through every sent image in the shown conversation that the zone holds, oldest first, and stop at the ends. Going only through one send would leave most images without a neighbour, since agents mostly send one file at a time.
- **Closing.** Escape, the close button, or a press outside the image. Focus returns to where it was. A press in the view from another zone gives it the keys, as for a sheet.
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
- `<file name>` is the sent name made safe by one rule on every platform: the last component by either separator; control characters, bidirectional overrides, and `<>:"/\|?*` replaced; a leading dot replaced, as a file manager would hide it; trailing dots and spaces removed; a Windows device name prefixed; at most 200 bytes, keeping the extension. Two names in one send that are then equal, ignoring case, get ` (2)`, worked out from the whole entry, so it is always the same.

**Writing.** The zone asks Brindle's `src/downloads.rs`, which makes the directories (readable by the user alone, and refused if one is a link), streams the pieces to a temporary name in the send's folder, and renames it. A complete file is the only thing that ever has the final name, so a second press, another window, or a second Brindle reuses what is there. It is never overwritten, even if the user has edited it. When two write at once, both have the same bytes, and a rename that fails because the file is now there counts as done.

A download is made without execute permission. On Windows, one from a remote gets a `Zone.Identifier` stream with `ZoneId=3`, so opening it warns as a file from the internet does. A volume that can't hold the stream leaves a log line.

**Progress and failure.** A zone downloads one file at a time, ahead of thumbnails. The link's row, or the image view, shows how much has arrived, then a failure and its reason, and a new press tries again. A second press while it runs does nothing. Closing the zone stops it, and a temporary file left by a crash goes with its folder.

**Sweeping.** Brindle sweeps in the background when it starts and once a day, since the terminal server has no part on this machine for a remote's session:

- A session's folder goes when nothing in it was written or shown for `[agent] attachments_keep_days`, and never sooner than a day, so 0 doesn't take a file away from under the user. Each show rewrites a small marker in the session's folder, outside the folder the user sees.
- All downloads together keep to 1 GiB. The least recently written sends go first, and never the one being downloaded.

The sweep doesn't ask whether a session still lives or another window shows it. Nothing depends on a download: the next press makes it again while the host keeps its copy. On Windows a file open in a program can't be removed, and stays for the next sweep.

### 9. Naming `image` in the app

The app names the `image` crate directly at the version in the lockfile, with no new features, as it does `resvg`. Decoding through `gpui::Image` gives Brindle no way to set limits or to keep only a scaled picture. The app has no closed dependency list (`ports R3` covers the crates below it).

### 10. What restarts and moves do

- **Core restart or upgrade:** entries are in the session's checkpoint, and copies are on disk. A live call whose copies were cut short is sent again by the tool process, and a `Looking` entry starts again. The temporary file is removed when the store is adopted.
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

"Sent files in the conversation", "Showing a sent file in its folder", and "Where a remote's sent file is" come from `agents-mcp-server`'s delta, since they aren't in the main specs until it is archived. When this change starts, compare them with the main specs again.

## Decisions by the user

Answered on 2026-12-22:

1. **One source.** "Why are we varying support for Claude with the files? I'd rather have the single mcp approach." So nothing here knows of a tool: the entry comes from `agents-mcp-server`.
2. **What a sent file that isn't an image does:** "For now, non-images should be a link that opens the folder they are in with them selected." So there is no preview, no Save As…, and no Copy Path. "For now" leaves room for more later.
3. **What the link does for a remote's file:** "Hmm, do we keep a folder for the each session? I'm thinking we download them under there." The host keeps one, and decision 8 makes its counterpart on the user's machine. The folder for each send, the 1 GiB bound, and the sweep are this design's.
4. **Escape closes the image view**, with the mockup's approval.

Taken as recommended, without asking:

5. **The image view's Show in Folder** in place of the mockup's Save As… and Copy Path follows from answer 2.
6. **Copies on the host go with the session** (decision 2), where the first plan kept them 14 days.
