# Design

## Context

See proposal.md for why. What the code does today:

- **Kept files.** An agent session has a store on the agent's host, `<attachments directory>/<YYYYMMDD-16 hex>`, bounded by `STORE_LIMIT` (64 MiB). `AGENT_READ_ATTACHMENT` reads one in pieces, answered by `ATTACHMENT`. The decisions are pure (`server/core/attachments.rs`); `kept.rs` is the shell.
- **The store is named to the agent** in `additionalDirectories` when the agent offers them. Whatever is in it, the agent may read.
- **Workers.** `server/core/agent_files.rs` reads files beside an agent on at most `MAX_SEARCHES` (4) workers, shared with file searches, under `catch_unwind`, with the outcome back on a channel.
- **Tool calls.** An entry keeps `rawInput` as bounded text. Nothing decodes the tool's name, which claude-agent-acp sends as `_meta.claudeCode.toolName` and `name` on the `tool_call` update. The input arrives in a later `tool_call_update`.
- **`SendUserFile`'s input**, from six local Claude transcripts: `files` (absolute path strings), `caption`, `status`, and sometimes `display`. No ACP capture of it exists yet.
- **The zone** opens one sheet at a time (`model/sheet.rs`), and draws only images the user attached, decoded by `gpui::Image` with no bound of Brindle's on dimensions.

## Goals / Non-Goals

**Goals:**
- One record that any source of sent files produces.
- A conversation that still shows what was sent after the file changes, moves, or goes, and after a reattach or a core restart.
- Nothing an agent sends can make Brindle run, fetch, or decode something unbounded.
- Any sent file is one press from the user's own file manager, wherever the agent runs.

**Non-Goals:**
- Previewing, opening, editing, dragging, or sharing sent files that aren't images.
- Animation: a GIF or WebP shows its first frame.
- Changing how the user's own attachments are kept or drawn.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| `Entry::Sent`, `SentFile`, `SentBody`, limits, `image_size` | pure | `transcript/src/{event,sent}.rs` |
| Reading a `SendUserFile` call into `SendRequest` | pure, v1's names only there | `remote-agent/src/acp/v1/decode.rs`, form in `acp/forms.rs` |
| When a send starts, what entry it makes | pure reducer | `acp/reduce/sent.rs` |
| Which path is allowed, what is evicted, what a copy becomes | pure | `server/core/sent.rs` |
| Copying and reading | shell, on a worker | `server/core/kept.rs`, `sent.rs`'s shell beside `agent_files.rs` |
| Opening the file, resolving a link | seam | `server/platform/{unix,windows}/files.rs` |
| Image order, view state, read queue, each file's showing state | GPUI-free model | `src/agent/model/sent.rs` |
| Original or download, safe names, where a download goes, what a sweep removes | pure | `src/agent/model/downloads.rs` |
| Writing downloads, and sweeping them | seam (permissions, Windows' mark) | `src/downloads.rs`, new |
| Showing a file in its folder | seam | `src/links.rs`, "opening links" |
| Tile and image view | components | `ui/src/components/` |

`src/downloads.rs` joins the `ports R4` table and `SEAMS`. `acp/reduce/sent.rs`, `transcript/src/sent.rs`, `src/agent/model/sent.rs`, and `src/agent/model/downloads.rs` join `fcis`'s "Whole pure modules" table and `PURE_MODULES`.

## Decisions

### 1. The record is an entry of its own

```
Entry::Sent { caption: Option<String>, store: StoreName, files: Vec<SentFile> }
SentFile    { name, path, body: SentBody }
SentBody    = Image { id, original: Original, kind: ImageType, width, height }
            | File  { id, original: Original }
            | NotKept { why: NotKept }
NotKept     = Missing | NotAFile | TooLarge { original: Original } | Unreadable | Network
Original    { path: Option<String>, bytes, modified }
```

`Original` is what the server saw on the handle it copied from: the real path after links, the length, and the modification time in nanoseconds. The path is absent when it isn't Unicode. `StoreName` is the name of the session's sent store (`YYYYMMDD-16 hex`), parsed as exactly that form, so a client may use it as a directory name whatever server sent it. Session ids can't serve: they are small numbers that a new holder uses again.

The entry carries no tool name, so both sources make the same thing. A file that couldn't be kept still has a row saying why, and an image without dimensions can't be represented.

An item on the tool call was the alternative. Tool calls sit in collapsed step groups, so the pictures would be hidden behind the line this change exists to replace.

The server adds the entry once every copy has ended, so no event changes it later. A file that goes from the store afterwards is found when it is read, as for attachments.

### 2. A call becomes a send when it completes

`acp/v1` reads the tool's name from `_meta.claudeCode.toolName`, exactly `SendUserFile`, and the paths and caption from the raw input before it is cut to its limit. Other agents have no such field, and an MCP tool's name starts with `mcp__`, so neither is mistaken for it.

- The reducer holds the request with the call's entry and starts it when the call's status becomes `completed`. A failed call sends nothing.
- The held request is checkpointed with the session, so a restart between the input and the completion loses nothing.
- The entry goes into the conversation the call belongs to, a subagent's included.
- The tool call's line stays, in its group.

**A replay.** A `session/load` into a fresh log replays old calls as completed. Their files are copied as they are now. One that has gone shows as missing.

### 3. Sent files have a store of their own

They go in a second store under the same attachments directory, named by the same rule, so its privacy checks, keep days, and sweep apply unchanged.

It must not be the session's attachment store. That one is named to the agent as a directory it may read, so copying a file there could hand the agent a file its own rules deny. The sent store is never in `additionalDirectories`.

A separate budget also stops sent files from using up the room for the user's own attachments.

### 4. Copying

A worker copies one send at a time per session, from the places the searches share. For each path, in order:

1. Resolve it: `~` as the agent's home, a relative path against the conversation's directory.
2. Refuse a network or device path (`plan` in `server/core/sent.rs`): on Windows anything but a drive path. Opening `\\host\share` would send the user's credentials to that host.
3. Resolve links to the real path, check that path by the same rule, and open it with `open_regular`, which refuses links, FIFOs, devices, and directories, and never waits.
4. Take the length and modification time from the open handle, and refuse a length over the limit. Copy at most that length to a temporary name, then rename. A file that ends early or grew is copied as far as the length read.
5. Decide the type from the bytes: `image_type` for PNG, JPEG, GIF, and WebP, then `image_size` over the header. An image whose dimensions can't be read, or over 50 megapixels, becomes a `File`, as does everything else.

SVG, HTML, PDF, and every other type are never decoded.

**What the server's reading means.** The server reads with the user's rights, which can be more than the agent's sandbox or rules give the agent. The bytes go only to the user's own Brindle: the agent gets nothing back.

### 5. Limits

| Limit | Value |
| --- | --- |
| Files in one send | 20; the rest are counted in the entry's caption line |
| One file | 50 MiB |
| A session's sent files | 256 MiB; a send that needs room removes the oldest sends' files first |
| Dimensions | 50 megapixels |
| Caption | 4 KiB, control characters replaced |
| Waiting sends per session | 8; a ninth shows its files as not kept |

An entry trimmed from the log or cleared takes its files with it.

### 6. Reading over the connection

`AGENT_READ_ATTACHMENT` gets `store: KeptStore` (`Attachments`, `Sent`), left out for attachments. The `ATTACHMENT` answer names its request, so it is unchanged. This is additive within client protocol 4 (`process R5`). The transcript `client-agent-sent-files` pins the entry and both reads; the existing `client-agent` transcripts stay byte for byte.

A remote needs nothing more: its server is the one with the files, and the relay carries the answers. Reads are pulled a piece at a time, so a large image can't fill the client's queue (`process R9`).

### 7. The zone

- **Thumbnails.** The model asks for images one at a time, only those near the visible rows, the open view's image first. A background task decodes with `image`'s limits (dimensions and 256 MiB of memory), scales to at most 264 px, and drops the original. The zone keeps at most 32 MiB of thumbnails, the least recently shown going first.
- **The image view** is one state: `Closed`, or `Open { entry, file, picture: Loading { got, total } | Shown | Failed(why) }`. It holds only the open image.
- **Previous and next** go through every sent image in the shown conversation that the zone holds, oldest first, and stop at the ends. Going only through one send would leave most images without a neighbour: four of the six sends in the transcripts looked at have one file.
- **Closing.** Escape, the close button, or a press outside the image. Focus returns to where it was.
- **The view and the zone's sheet exclude each other**, so one overlay is open at a time (`types R1`). A file that isn't an image opens neither.
- **Failures** of the picture show in place: `No longer kept`, `Can't be drawn`, or the server's reason. **Show in Folder** stays, since the original may still be there.

### 8. Showing a file in its folder

A press on a link, or Show in Folder in the image view, does one thing: it shows a file selected in the system's file manager. Nothing is opened or run.

**Which file.** A pure function chooses from the zone's host and what a background task found at the original's path:

- **The original**, when the agent runs on this machine and that path is a regular file whose length and modification time are those in the entry. That costs one `symlink_metadata` a press. An edit that keeps both goes unnoticed, and then the user sees the newer file at its own path, which is harmless. This also serves a file too large to copy, and one whose copy has gone.
- **A download of the kept copy** otherwise: always for a remote, and here when the original changed, moved, or went.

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

**The file manager.** gpui's `App::reveal_path`, read at 0.3.0:

| | Linux | Windows | Test platform |
| --- | --- | --- | --- |
| Does | asks the desktop portal's `OpenDirectory`, with an activation token on Wayland | `SHOpenFolderAndSelectItems` | `unimplemented!()` |
| Selects the file | yes, when the desktop has a file manager that answers `org.freedesktop.FileManager1`, which the portal calls (Nautilus does here) | yes | |
| Otherwise | opens the folder with nothing selected, by the portal or, with no portal, by `xdg-open` and the like | opens the folder, on one known error | |
| When all of it fails | a log line; the caller hears nothing | a log line | |

So `src/links.rs` gets `show_in_folder`, which answers as `open` does:

- **Linux** calls `reveal_path`. Calling `FileManager1` directly would report failures, but without the token, which only gpui can get for the press, GNOME may leave the window behind Brindle's. Brindle checks that the file is there first. A desktop with no file manager is the one failure that reaches only the log, so the link's tooltip names the path that was shown.
- **Windows** uses the Explorer call `links.rs` already has (`/select,`), which reports a failure to start.
- **`BRINDLE_FOLDER_OPENER`** names a program to run instead, with the file's path as its one argument. Tests record with it. It isn't `BRINDLE_LINK_OPENER`: that is often a browser, which would open the file. `main` reads it once into `Settings`, as it does the other.

### 9. Naming `image` in the app

The app names the `image` crate directly at the version in the lockfile, with no new features, as it does `resvg`. Decoding through `gpui::Image` gives Brindle no way to set limits or to keep only a scaled picture. The app has no closed dependency list (`ports R3` covers the crates below it).

### 10. What restarts do

- **Core restart or upgrade:** entries and held requests are in the session's checkpoint, and copies are on disk. A copy in progress starts again from its held request. The temporary file is removed by the store's sweep.
- **Brindle crash:** nothing is lost. The zone reads again, finished downloads are found by their names, and an unfinished one starts over at the next press.
- **Holder:** unchanged (`process R1`).
- **An older core or client:** protocol 4 is amended in place by the user's decision as its only consumer, so a mix with an older build has no special handling.

## Design system

| Part | Follows | Differences |
| --- | --- | --- |
| Thumbnail tile: a picture over a name | Attachment, https://ui.shadcn.com/docs/components | approved gap: a 132 px tile with the picture on top, from the mockup approved on 2026-12-22 |
| A file's link, with its progress or failure in its description | Attachment, `sm`, with `on_press`, and its uploading and error states | none |
| Image view | Dialog, https://ui.shadcn.com/docs/components/dialog | approved gap: it fills the zone and not the window, from the same mockup |
| Show in Folder | Button, https://ui.shadcn.com/docs/components/button | none; it takes the place of the mockup's Save As… and Copy Path |
| Previous and next | Carousel's previous and next buttons, https://ui.shadcn.com/docs/components/carousel | constraint: no sliding (gpui can't transform a `div`) |
| Loading | Progress, Skeleton | none |

## Risks / Trade-offs

- [The ACP form of `SendUserFile` was read from the adapter and local transcripts, not captured] → Task 1.1 captures it first.
- [Claude Code renames the tool or its input] → The call shows as an ordinary tool line, as today; a fixture pins the shape.
- [Thumbnails over a slow remote use the link] → One read at a time, visible rows only.
- [Disk use of up to 256 MiB a session for 14 days] → The existing keep-days setting governs it, and 0 removes it at once.
- [A reload shows a file as it is now, not as it was sent] → Only for a conversation the server had no log of. The README says so.
- [On Linux `~/.brindle` is a hidden directory, which a snap program, such as Ubuntu's Firefox, may not read] → The file manager shows and selects the file, but such a program may fail to open it there, and the user copies it out first. The README says so.
- [A download the user edits is removed with its folder] → Editing it counts as use, and the README says to move a file worth keeping.
- [No file manager on a Linux desktop] → Nothing appears, and only the log says why. The tooltip has the path.

## Migration Plan

No data to move. Rolling back leaves stores that the sweep removes after their keep days.

## Decisions by the user

Answered on 2026-12-22:

1. **What a sent file that isn't an image does:** "For now, non-images should be a link that opens the folder they are in with them selected." So there is no preview, no Save As…, and no Copy Path. "For now" leaves room for more later.
2. **What the link does for a remote's file:** "Hmm, do we keep a folder for the each session? I'm thinking we download them under there." The host keeps one, and decision 8 makes its counterpart on the user's machine. The folder for each send, the 1 GiB bound, and the sweep are this design's.

Taken as recommended, without asking:

3. **Files when Remote Control is off** are left to `agents-mcp-server`. Turning file links and local images in messages into sent files would copy files an agent only mentioned, and would reverse the rule that images in messages are never drawn.
4. **The image view's Show in Folder** in place of the mockup's Save As… and Copy Path follows from answer 1.
