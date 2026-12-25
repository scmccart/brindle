//! The rows of a sent-files entry (OpenSpec change `agents-mcp-server`,
//! decision 14): what the zone shows of the files an agent sent, what a
//! press on one found, and the palette that lists them.
//!
//! A whole pure module (`fcis R1`–`R3`): the entry and where its agent runs
//! in, the rows out.
//!
//! Everything here is an agent's text, made safe when the entry was made
//! (`brindle_transcript::sent`): a name, a path and a caption never hide or
//! reorder anything. This module only chooses words, so the heading, a row's
//! description, the plain text and the dump's lines say one thing.
//!
//! It also decides what is done about the server's copies (OpenSpec change
//! `agents-sent-files`, decisions 7 and 8): what a press shows, which copy is
//! read (the open image's, then the one downloading, then a thumbnail's, one
//! at a time, whose pieces the connection asks for: OpenSpec change
//! `remotes-pace-transfers`, decision 4), and where the image view moves. The
//! entity takes what there is to do ([`ChatModel::sent_work`]) and says how it
//! went; nothing here reads, writes, or decodes.

use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;

use brindle_remote_protocol::client::{NoPicture, PictureEdge};
use brindle_term_core::shell_integration::PathStyle;

use crate::agent::transcript::{Entry, EntryId, Original, SentFile, SentFiles, SentId, SentState, ThreadId};
use crate::directory_palette;
use crate::server::agent::ReadPurpose;

use super::downloads::{self, OriginalNow, Source, Target};
use super::pictures::{CopyName, ImageState, OpenImage, Pieces, Progress, Server, Shot, THUMBNAIL_WITHIN, Thumbnail, Thumbnails, Way, shots};
use super::{BlockBody, ChatModel, Direction, Link, NotSent, ReplyError, RequestId, SessionHandle, Shown, Splice, Which, ZoneSheet};

/// Where the agent that sent the files runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the machine Brindle runs on: a file's folder is on this computer.
    Here,
    /// On a remote: a file's folder isn't on this computer, so a row names
    /// the host and the path there, and leads to a download of the server's
    /// copy.
    Remote {
        /// The endpoint, as the zone's other texts name it.
        host: String,
        /// Its home directory, once its server said it, so `~` stands for it.
        home: Option<String>,
        /// How the endpoint writes a path.
        style: PathStyle,
    },
}

/// One file of a sent-files entry, as the zone draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentRow {
    /// Its place in the entry, which the pointer steps name it by.
    pub index: usize,
    /// The name the agent's path ends in.
    pub name: String,
    /// What follows the name, short enough to leave it room: its size, or
    /// that it is still being looked at.
    pub description: Option<String>,
    /// The line under the name, which may be long: where a remote's file is,
    /// or why the file isn't shown.
    pub under: Option<String>,
    /// Whether the file can't be shown (its row is in the error state).
    pub error: bool,
    /// The path a press on the row is for: the real one of a file of this
    /// machine, when it is plain, or where the file was, when the server kept
    /// a copy to download.
    pub show: Option<String>,
    /// The path in full, for the row's tooltip (on a remote with its host),
    /// or the download's once there is one.
    pub tip: String,
    /// Where it was sent from, in full, whatever a press came to.
    pub from: String,
    /// What a press that showed it came to, where that isn't the file as it
    /// was sent under its own name.
    pub came_to: Option<String>,
    /// How a press on it goes, while it does and once it failed.
    pub showing: Option<RowShowing>,
}

impl SentRow {
    /// A row that nobody pressed; what depends on its state follows.
    fn new(index: usize, name: &str, from: String) -> Self {
        let tip = from.clone();
        Self { index, name: name.to_string(), description: None, under: None, error: false, show: None, tip, from, came_to: None, showing: None }
    }

    /// The tooltip of a picture, which has no line for any of it: its whole
    /// name, where it was sent from, and what a press came to.
    fn picture_tip(&self) -> String {
        let came_to = match self.showing {
            Some(RowShowing::Failed) => self.under.clone(),
            Some(RowShowing::Downloading { .. }) | None => (self.tip != self.from).then(|| format!("{DOWNLOADED_TO} {}", self.tip)),
        };
        [Some(self.name.clone()), Some(self.from.clone()), came_to].into_iter().flatten().collect::<Vec<_>>().join("\n")
    }
}

/// What a picture's tooltip says before the path of its download.
const DOWNLOADED_TO: &str = "downloaded to";

/// How showing a file in its folder goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowShowing {
    /// Its copy is on its way, or waits for its turn; `total` once the
    /// server said it.
    Downloading { got: u64, total: Option<u64> },
    Failed,
}

/// One item of a send as the zone draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentItem {
    File(SentRow),
    Picture(Tile),
}

/// A picture of a send, as a thumbnail's tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub index: usize,
    pub name: String,
    /// Its tooltip: its whole name, which the tile cuts, and where it is.
    pub tip: String,
    /// Its own width and height, from its header, so the tile has its size
    /// before the picture is here.
    pub size: (u32, u32),
    pub copy: CopyName,
    pub thumbnail: Thumbnail,
}

/// What the image view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageFacts {
    pub name: String,
    /// The name's tooltip, as its tile's.
    pub tip: String,
    pub at: usize,
    pub of: usize,
    pub state: ImageFactState,
    /// What Show in Folder presses, when it leads anywhere.
    pub show: Option<SentAt>,
    /// A line under the header, and whether it is a failure.
    pub note: Option<(String, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageFactState {
    Loading { got: u64, total: Option<u64> },
    Decoding,
    Shown,
    Failed(String),
}

/// The line over the rows: how many files were sent, or how many images when
/// all of them are pictures.
pub fn heading(files: &SentFiles) -> String {
    let count = files.len();
    let pictures = shots(files).count();
    let (word, many) = if count > 0 && pictures == count { ("image", "images") } else { ("file", "files") };
    format!("Sent {count} {}", if count == 1 { word } else { many })
}

/// The most lines of a caption the zone draws. A caption's 4 KiB may be two
/// thousand line breaks, which would push the files out of view.
const SHOWN_CAPTION_LINES: usize = 20;

/// A caption as the zone draws it: its first [`SHOWN_CAPTION_LINES`] lines,
/// and how many more there are.
pub fn caption(text: &str) -> (&str, usize) {
    let more = text.lines().count().saturating_sub(SHOWN_CAPTION_LINES);
    let end = match more {
        0 => text.len(),
        _ => text.match_indices('\n').nth(SHOWN_CAPTION_LINES - 1).map_or(text.len(), |(at, _)| at),
    };
    (text[..end].trim_end(), more)
}

/// What a row says of a file still being looked at.
pub const LOOKING: &str = "looking\u{2026}";

/// The rows of `files`, in the order sent.
pub fn rows(files: &SentFiles, place: &Place) -> Vec<SentRow> {
    match files {
        SentFiles::Looking { files } => files
            .iter()
            .enumerate()
            .map(|(index, file)| SentRow {
                description: Some(LOOKING.to_string()),
                ..SentRow::new(index, &file.name, tip(place, &file.path))
            })
            .collect(),
        SentFiles::Looked { files } => files
            .iter()
            .enumerate()
            .map(|(index, file)| match &file.state {
                SentState::There { original, .. } => {
                    // The real path is the file's, once links are followed;
                    // the agent's own is what it said.
                    let at = original.path.as_deref().unwrap_or(&file.path);
                    let tip = tip(place, at);
                    // A row leads somewhere when the original is on this
                    // machine and its real path is plain, or when the
                    // server kept a copy, which a press downloads.
                    let kept = file.kept().is_some();
                    let show = match (place, &original.path) {
                        (Place::Here, Some(path)) => Some(path.clone()),
                        (Place::Here | Place::Remote { .. }, _) if kept => Some(at.to_string()),
                        (Place::Here, None) | (Place::Remote { .. }, None | Some(_)) => None,
                    };
                    let under = match place {
                        Place::Here => None,
                        Place::Remote { .. } => Some(tip.clone()),
                    };
                    SentRow { description: Some(crate::agent::model::size(original.bytes)), under, show, ..SentRow::new(index, &file.name, tip) }
                }
                SentState::NotShown { why } => {
                    SentRow { under: Some(why.words().to_string()), error: true, ..SentRow::new(index, &file.name, tip(place, &file.path)) }
                }
            })
            .collect(),
    }
}

/// A sent file of a zone that a press or the palette shows in its folder.
/// Entry numbers are each conversation's own (`types R3`), so it names the
/// conversation too, and the path, which no other file under the same
/// number has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentAt {
    pub shown: Shown,
    pub entry: EntryId,
    /// Its place in the entry.
    pub index: usize,
    /// The real path that is shown in its folder.
    pub path: String,
}

/// The Show Sent File in Folder… palette's title.
pub const SHOW_SENT_PALETTE_TITLE: &str = "Show a sent file in its folder…";

/// A row of the Show Sent File in Folder… palette: the file's name, and the
/// file, whose path is the row's detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentChoice {
    pub name: String,
    pub at: SentAt,
}

/// What asked for a sent file to be shown in its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownBy {
    /// A press on its row, which says what went wrong.
    Row,
    /// The palette: its row may be out of view, so the window's notice line
    /// says what went wrong as well.
    Palette,
}

/// What the last press on a file came to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Note {
    /// Why it can't be shown, in words.
    Failed(String),
    /// The original was shown, and it isn't as it was sent.
    Changed,
    /// The download of it was shown, which is here.
    Downloaded(String),
}

/// What a row says before the name a download was saved under, when it isn't
/// the name that was sent.
pub const SAVED_AS: &str = "saved as";

/// What an original that was shown and isn't as it was sent says.
pub const CHANGED: &str = "changed since it was sent";

/// A file that was pressed, and the server's copy of it, if it kept one: an
/// entry's number may come to be another entry's, a copy's never does.
type Pressed = (SentAt, Option<CopyName>);

/// What the last press on each file came to.
#[derive(Clone, Debug, Default)]
struct SentNotes(Vec<(Pressed, Note)>);

impl SentNotes {
    /// Another log is in place, which may be the same session's again: only
    /// a file with a copy is surely the one that was pressed.
    fn renumbered(&mut self) {
        self.0.retain(|((_, copy), _)| copy.is_some());
    }

    /// `file` was tried: `note` in place of what was said of it. Whether that
    /// changed anything.
    fn tried(&mut self, file: Pressed, note: Option<Note>) -> bool {
        let old = self.0.iter().position(|(own, _)| *own == file).map(|held| self.0.swap_remove(held).1);
        let changed = old != note;
        self.0.extend(note.map(|note| (file, note)));
        changed
    }

    fn of(&self, file: &Pressed) -> Option<&Note> {
        self.0.iter().find(|(own, _)| own == file).map(|(_, note)| note)
    }
}

/// What the entity does next about sent files. It does each at once, slow
/// things on the background executor, and says how it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentWork {
    /// Look at the original, on this machine, and for a download that is
    /// already there; [`ChatModel::sent_looked`] is told.
    Look { at: SentAt, original: Option<Original>, target: Option<Target> },
    /// Read a copy from `offset` to its end, or its small picture `within`
    /// an edge ([`ChatModel::sent_asked`]).
    Read { id: SentId, offset: u64, purpose: ReadPurpose, within: Option<PictureEdge> },
    /// The read that went out as this request isn't wanted any more, for
    /// now or for good.
    Drop(RequestId),
    /// Add pieces to the download, starting it with the first (`starts`) and
    /// giving it its name after the last (`ends`);
    /// [`ChatModel::sent_written`] is told.
    Write { at: SentAt, target: Target, remote: bool, starts: bool, ends: bool, pieces: Pieces },
    /// Give the download that is being written up, leaving nothing of it.
    Abandon,
    /// Show the file at `path` in its folder; `download` when it is one.
    /// [`ChatModel::sent_shown`] is told.
    Show { at: SentAt, path: String, download: Option<Target> },
    /// Decode a thumbnail ([`ChatModel::thumbnail_decoded`]).
    Thumbnail { shot: Shot, pieces: Pieces },
    /// Decode the open image ([`ChatModel::image_decoded`]).
    Image { shot: Shot, pieces: Pieces },
    /// Say on the window's notice line why a file can't be shown.
    Say(String),
}

/// A copy that has to be downloaded to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fetch {
    copy: SentId,
    target: Target,
    remote: bool,
    /// What the original was found to be.
    original: OriginalNow,
}

/// How far a press on a file is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Looking,
    /// Behind another download.
    Waiting(Fetch),
    Downloading { fetch: Fetch, progress: Progress, disk: Disk },
    /// The file manager was asked: `note` once it showed it.
    Opening { note: Option<Note> },
}

/// How far a download is on the disk. The connection asks for no more than
/// the disk is behind by a few MiB, since it is told what was written
/// ([`ChatModel::sent_written`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Disk {
    /// The bytes that were written.
    written: u64,
    /// The bytes that are being written, one lot at a time; `None` while
    /// nothing is.
    writing: Option<u64>,
    /// What came since.
    waiting: Pieces,
}

impl Disk {
    fn is_idle(&self) -> bool {
        self.writing.is_none() && self.waiting.0.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Showing {
    file: Pressed,
    by: ShownBy,
    step: Step,
}

/// Who a read is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reader {
    Image(CopyName),
    Download(SentAt),
    Thumbnail(SentId),
}

impl Reader {
    fn purpose(&self) -> ReadPurpose {
        match self {
            Self::Image(_) => ReadPurpose::Shown,
            Self::Download(_) => ReadPurpose::Download,
            Self::Thumbnail(_) => ReadPurpose::Thumbnail,
        }
    }
}

/// A read, for `reader` from byte `at` of copy `id`, or of the small picture
/// that the server makes of it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wanted {
    reader: Reader,
    id: SentId,
    at: u64,
    way: Way,
}

/// The read on its way: `wanted.at` is where its next piece starts.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reading {
    wanted: Wanted,
    /// Once it went.
    request: Option<RequestId>,
}

/// What the zone knows and does of the server's copies.
#[derive(Clone, Debug, Default)]
pub(super) struct SentModel {
    notes: SentNotes,
    /// The files that were pressed and aren't shown yet, in the order
    /// pressed.
    showing: Vec<Showing>,
    /// The open image, while the zone's sheet is [`ZoneSheet::Image`].
    image: Option<OpenImage>,
    /// The pictures' [`mark`](super::list::facts::Pictures::mark) that the
    /// open image's place was counted at.
    counted: (usize, Option<EntryId>, Option<EntryId>),
    /// The requests that waited when the open image was last looked at:
    /// another one closes it ([`ChatModel::asking`]).
    seen_waiting: BTreeSet<(Option<ThreadId>, EntryId)>,
    thumbnails: Thumbnails,
    /// The one read on its way.
    reading: Option<Reading>,
    /// A thumbnail's read couldn't go: none is tried until the link is back
    /// or the view changes.
    held: bool,
    work: VecDeque<SentWork>,
    /// Entries whose rows say something else now.
    redraw: Vec<(Shown, EntryId)>,
}

/// Why the pictures in view are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// The person's view moved, which also tries a read that couldn't go
    /// again.
    Moved,
    /// The same items are in view, and one changed, or they show again. An
    /// agent's text does that many times a second, so a read that couldn't
    /// go stays as it is.
    Again,
}

/// What a copy that has gone says, and every refusal's words.
fn refused(why: &ReplyError) -> String {
    match gone(why) {
        true => downloads::not_kept(crate::agent::transcript::NotKept::Gone).to_string(),
        false => super::queue::without_session(why.text()).to_string(),
    }
}

/// Whether the server says that it no longer has the copy.
fn gone(why: &ReplyError) -> bool {
    match why {
        ReplyError::Failed(text) => text.ends_with("no longer kept"),
        ReplyError::Unanswered(_) | ReplyError::NoPicture(..) => false,
    }
}

/// What a row says while its file is on its way.
fn downloading_text(got: u64, total: Option<u64>) -> String {
    match total {
        Some(total) => format!("downloading\u{2026} {} of {}", super::size(got), super::size(total)),
        None => "downloading\u{2026}".to_string(),
    }
}

impl SentModel {
    fn showing(&mut self, at: &SentAt) -> Option<&mut Showing> {
        self.showing.iter_mut().find(|showing| showing.file.0 == *at)
    }

    /// What `file`'s row says of a press.
    fn row(&self, file: &Pressed) -> Option<RowShowing> {
        let showing = self.showing.iter().find(|showing| showing.file == *file)?;
        match &showing.step {
            Step::Waiting(_) => Some(RowShowing::Downloading { got: 0, total: None }),
            Step::Downloading { progress, .. } => Some(RowShowing::Downloading { got: progress.got, total: progress.total }),
            // A moment each.
            Step::Looking | Step::Opening { .. } => None,
        }
    }

    /// `at`'s rows are drawn again.
    fn redraw(&mut self, at: &SentAt) {
        let entry = (at.shown, at.entry);
        if !self.redraw.contains(&entry) {
            self.redraw.push(entry);
        }
    }

    /// The press on `at` is over, with `note` to say of it.
    fn end(&mut self, at: &SentAt, note: Option<Note>) {
        let Some(index) = self.showing.iter().position(|showing| showing.file.0 == *at) else { return };
        let Showing { file, by, step } = self.showing.remove(index);
        if let Step::Downloading { .. } = step {
            self.work.push_back(SentWork::Abandon);
        }
        if let (ShownBy::Palette, Some(Note::Failed(why))) = (by, &note) {
            self.work.push_back(SentWork::Say(format!("couldn't show {} in its folder: {why}", at.path)));
        }
        self.notes.tried(file, note);
        self.redraw(at);
    }

    fn fail(&mut self, at: &SentAt, why: impl Into<String>) {
        self.end(at, Some(Note::Failed(why.into())));
    }

    /// The file manager is asked to show `path` for the press on `at`.
    fn open(&mut self, at: &SentAt, path: String, download: Option<Target>, note: Option<Note>) {
        let Some(showing) = self.showing(at) else { return };
        showing.step = Step::Opening { note };
        self.work.push_back(SentWork::Show { at: at.clone(), path, download });
        self.redraw(at);
    }

    /// A new session, or another conversation: nothing sent before is
    /// answered, and nothing pressed before is shown.
    pub(super) fn start_over(&mut self) {
        if self.showing.iter().any(|showing| matches!(showing.step, Step::Downloading { .. })) {
            self.work.push_back(SentWork::Abandon);
        }
        self.showing.clear();
        self.notes.0.clear();
        self.drop_reading();
        self.held = false;
        self.thumbnails.lost();
    }

    /// Another log is in place: a reconnect's replay, or what a rewind left.
    pub(super) fn renumbered(&mut self) {
        self.notes.renumbered();
    }

    /// The zone's sheet is no image's any more.
    pub(super) fn close_image(&mut self) {
        self.image = None;
    }

    /// What there is to do about reads: the one that is wanted goes out,
    /// once another that was on its way is dropped. None while the one on
    /// its way is the one wanted.
    fn next_read(&mut self, online: bool) -> Option<SentWork> {
        let wanted = self.wanted_read(online);
        if self.reading.is_some() {
            let same = self.reading.as_ref().map(|reading| &reading.wanted) == wanted.as_ref();
            return if same { None } else { self.reading.take()?.request.map(SentWork::Drop) };
        }
        let wanted = wanted?;
        let within = match wanted.way {
            Way::Small => Some(THUMBNAIL_WITHIN),
            Way::Whole => None,
        };
        let work = SentWork::Read { id: wanted.id, offset: wanted.at, purpose: wanted.reader.purpose(), within };
        self.reading = Some(Reading { wanted, request: None });
        Some(work)
    }

    /// The read that is wanted now, from where it is: the open image's, then
    /// a download's, which is one at a time, then a thumbnail's, a new one
    /// only when one may go (`online`).
    fn wanted_read(&mut self, online: bool) -> Option<Wanted> {
        if let Some((copy, (id, at))) = self.image.as_ref().and_then(|image| Some((image.shot.copy.clone(), image.next()?))) {
            return Some(Wanted { reader: Reader::Image(copy), id, at, way: Way::Whole });
        }
        if !self.showing.iter().any(|showing| matches!(showing.step, Step::Downloading { .. }))
            && let Some(showing) = self.showing.iter_mut().find(|showing| matches!(showing.step, Step::Waiting(_)))
            && let Step::Waiting(fetch) = &showing.step
        {
            showing.step = Step::Downloading { fetch: fetch.clone(), progress: Progress::default(), disk: Disk::default() };
        }
        let on_its_way = self.reading.as_ref().map(|reading| &reading.wanted.reader);
        for showing in &self.showing {
            if let Step::Downloading { fetch, progress, disk } = &showing.step {
                let reader = Reader::Download(showing.file.0.clone());
                // One that was dropped for an image starts again only once
                // the disk has all that came of it.
                let goes = !progress.is_whole() && (disk.is_idle() || on_its_way == Some(&reader));
                return goes.then_some(Wanted { reader, id: fetch.copy, at: progress.got, way: Way::Whole });
            }
        }
        // One on its way while the link is down is answered with its loss.
        let (id, at) = if online && !self.held {
            self.thumbnails.next()?
        } else if matches!(on_its_way, Some(Reader::Thumbnail(_))) {
            self.thumbnails.reading()?
        } else {
            return None;
        };
        Some(Wanted { reader: Reader::Thumbnail(id), id, at, way: self.thumbnails.way() })
    }

    /// The read on its way isn't wanted any more.
    fn drop_reading(&mut self) {
        let request = self.reading.take().and_then(|reading| reading.request);
        self.work.extend(request.map(SentWork::Drop));
    }

    /// What came of the download for `at` goes to the disk, unless
    /// something of it is being written.
    fn write_on(&mut self, at: &SentAt) {
        let Some(Showing { step: Step::Downloading { fetch, progress, disk }, .. }) = self.showing(at) else { return };
        if disk.writing.is_some() || disk.waiting.0.is_empty() {
            return;
        }
        let pieces = std::mem::take(&mut disk.waiting);
        let bytes = pieces.0.iter().map(|piece| piece.len() as u64).sum();
        disk.writing = Some(bytes);
        let (starts, ends) = (disk.written == 0, progress.is_whole());
        let (target, remote) = (fetch.target.clone(), fetch.remote);
        self.work.push_back(SentWork::Write { at: at.clone(), target, remote, starts, ends, pieces });
    }

    /// The open image, while it is `copy`.
    fn image(&mut self, copy: &CopyName) -> Option<&mut OpenImage> {
        self.image.as_mut().filter(|image| image.shot.copy == *copy)
    }

    /// A piece for `reader` came.
    fn piece(&mut self, reader: Reader, offset: u64, total: u64, data: Vec<u8>) {
        match reader {
            Reader::Image(copy) => {
                let Some(image) = self.image(&copy) else { return };
                if let Some(pieces) = image.piece(offset, total, data) {
                    let shot = image.shot.clone();
                    self.work.push_back(SentWork::Image { shot, pieces });
                }
            }
            Reader::Download(at) => {
                let Some(Showing { step: Step::Downloading { progress, disk, .. }, .. }) = self.showing(&at) else { return };
                match progress.take(offset, total, data.len()) {
                    Ok(_) => {
                        disk.waiting.0.push(data);
                        self.write_on(&at);
                        self.redraw(&at);
                    }
                    Err(super::pictures::OutOfStep) => self.fail(&at, super::attach::UNREADABLE_ANSWER),
                }
            }
            Reader::Thumbnail(id) => {
                if let Some((shot, pieces)) = self.thumbnails.piece(id, offset, total, data) {
                    self.work.push_back(SentWork::Thumbnail { shot, pieces });
                }
            }
        }
    }

    /// The read for `reader` came to nothing: `gone` when the server has no
    /// such copy any more, `refused` when it would say the same again.
    fn read_failed(&mut self, reader: Reader, why: String, gone: bool, refused: bool) {
        match reader {
            Reader::Image(copy) => {
                if let Some(image) = self.image(&copy) {
                    image.state = ImageState::Failed(why);
                }
            }
            Reader::Download(at) => {
                let changed = match self.showing(&at) {
                    Some(Showing { step: Step::Downloading { fetch, .. }, .. }) => gone && fetch.original == OriginalNow::Changed,
                    Some(_) | None => return,
                };
                if changed {
                    // Nothing says any more what it was: it shows as it is.
                    self.work.push_back(SentWork::Abandon);
                    self.open(&at, at.path.clone(), None, Some(Note::Changed));
                } else {
                    self.fail(&at, why);
                }
            }
            Reader::Thumbnail(_) if refused => self.thumbnails.refused(),
            Reader::Thumbnail(_) => {
                self.thumbnails.lost();
                self.held = true;
            }
        }
    }
}

impl ChatModel {
    /// The rows of sent-files entry `entry` of list `which`, each with what
    /// a press on it does or came to: how much of its copy has arrived, or
    /// why it couldn't be shown, under its name and in its tooltip, which the
    /// pointer that pressed opens over the line. Its size goes then, as for a
    /// file that isn't shown.
    pub fn sent_rows(&self, which: Which, entry: EntryId, files: &SentFiles, place: &Place) -> Vec<SentRow> {
        let mut rows = rows(files, place);
        for row in &mut rows {
            let Some(at) = self.sent_at(which, entry, row) else { continue };
            let file = (at, copy_name(files, row.index));
            row.showing = self.sent.row(&file);
            if let Some(RowShowing::Downloading { got, total }) = row.showing {
                row.description = Some(downloading_text(got, total));
                continue;
            }
            match self.sent.notes.of(&file) {
                Some(Note::Failed(why)) => {
                    row.tip = format!("{}: {why}", row.tip);
                    row.description = None;
                    row.under = Some(why.clone());
                    row.error = true;
                    row.showing = Some(RowShowing::Failed);
                }
                Some(Note::Changed) => {
                    row.under = Some(CHANGED.to_string());
                    row.came_to = row.under.clone();
                }
                Some(Note::Downloaded(path)) => {
                    row.tip = path.clone();
                    // A name that was changed, so that Explorer reads
                    // nothing of the file by showing it, is said.
                    let saved = path.rsplit(['/', '\\']).next().unwrap_or_default();
                    if saved != row.name {
                        let saved = format!("{SAVED_AS} {saved}");
                        row.under = Some(row.under.take().map_or(saved.clone(), |under| format!("{under} \u{b7} {saved}")));
                        row.came_to = Some(saved);
                    }
                }
                None => {}
            }
        }
        rows
    }

    /// The files of the entry `at` names, while the zone holds it.
    fn sent_files(&self, at: &SentAt) -> Option<&SentFiles> {
        let held = match at.shown {
            Shown::Main => self.held(at.entry),
            Shown::Child(_) if at.shown == self.shown() => self.shown_held(at.entry),
            Shown::Child(_) => None,
        };
        let Entry::Sent { files, .. } = held? else { return None };
        Some(files)
    }

    /// A press on `at`, or Show in Folder of the image view: the file is
    /// looked at first. A second press while the first goes on is nothing.
    pub fn press_sent(&mut self, at: SentAt, place: &Place, by: ShownBy) {
        let Some(files @ SentFiles::Looked { files: looked }) = self.sent_files(&at) else { return };
        let Some(SentFile { state: SentState::There { original, .. }, .. }) = looked.get(at.index) else { return };
        let file = (at.clone(), copy_name(files, at.index));
        let target = downloads::target(looked, at.index);
        let original = match place {
            Place::Here if original.path.is_some() => Some(original.clone()),
            Place::Here | Place::Remote { .. } => None,
        };
        if self.sent.showing(&at).is_some() {
            return;
        }
        if self.sent.notes.tried(file.clone(), None) {
            self.sent.redraw(&at);
        }
        self.sent.showing.push(Showing { file, by, step: Step::Looking });
        self.sent.work.push_back(SentWork::Look { at, original, target });
    }

    /// `at`'s original is `now`, and `there` is the download of it that is
    /// already there, or why that can't be told.
    pub fn sent_looked(&mut self, at: &SentAt, now: OriginalNow, there: Result<Option<String>, String>, place: &Place) {
        match self.sent.showing(at) {
            Some(Showing { step: Step::Looking, .. }) => {}
            Some(_) | None => return,
        }
        let looked = match self.sent_files(at) {
            Some(SentFiles::Looked { files }) => files,
            // Trimmed or cleared since.
            Some(SentFiles::Looking { .. }) | None => return self.sent.end(at, None),
        };
        let Some(copy) = looked.get(at.index).and_then(downloads::copy_of) else { return self.sent.end(at, None) };
        let source = downloads::source(now, copy);
        let kept = looked.get(at.index).and_then(SentFile::kept).map(|(_, id)| id);
        let fetch = downloads::target(looked, at.index).zip(kept).map(|(target, copy)| Fetch {
            copy,
            target,
            remote: matches!(place, Place::Remote { .. }),
            original: now,
        });
        match (source, fetch, there) {
            (Source::Original, _, _) => self.sent.open(at, at.path.clone(), None, None),
            (Source::ChangedOriginal, _, _) => self.sent.open(at, at.path.clone(), None, Some(Note::Changed)),
            (Source::Download, Some(fetch), Ok(Some(path))) => {
                self.sent.open(at, path.clone(), Some(fetch.target), Some(Note::Downloaded(path)));
            }
            (Source::Download, Some(fetch), Ok(None)) => {
                if let Some(showing) = self.sent.showing(at) {
                    showing.step = Step::Waiting(fetch);
                }
                self.sent.redraw(at);
            }
            (Source::Download, _, Err(why)) => self.sent.fail(at, why),
            // A copy that is kept has a place to go.
            (Source::Download, None, Ok(_)) => self.sent.end(at, None),
            (Source::Neither(why), _, _) => self.sent.fail(at, downloads::not_kept(why)),
        }
    }

    /// The download for `at` was written on: `Some` path once it is whole
    /// and has its name. The read it is written from, and up to where, so
    /// that more of it comes.
    pub fn sent_written(&mut self, at: &SentAt, written: Result<Option<String>, String>) -> Option<(RequestId, u64)> {
        let Some(Showing { step: Step::Downloading { fetch, disk, .. }, .. }) = self.sent.showing(at) else { return None };
        disk.written += disk.writing.take().unwrap_or_default();
        let (target, upto) = (fetch.target.clone(), disk.written);
        match written {
            Ok(None) => {
                self.sent.write_on(at);
                let reading = self.sent.reading.as_ref().filter(|reading| reading.wanted.reader == Reader::Download(at.clone()))?;
                return Some((reading.request?, upto));
            }
            Ok(Some(path)) => self.sent.open(at, path.clone(), Some(target), Some(Note::Downloaded(path))),
            Err(why) => self.sent.fail(at, why),
        }
        None
    }

    /// The file manager showed `at`, or why it didn't.
    pub fn sent_shown(&mut self, at: &SentAt, shown: Result<(), String>) {
        let note = match self.sent.showing(at) {
            Some(Showing { step: Step::Opening { note }, .. }) => note.clone(),
            Some(_) | None => return,
        };
        match shown {
            Ok(()) => self.sent.end(at, note),
            Err(why) => self.sent.fail(at, why),
        }
    }

    /// What the entity does next about sent files, until there is nothing.
    pub fn sent_work(&mut self) -> Option<SentWork> {
        let online = self.session.link() == Link::Up && self.session.handle() == SessionHandle::Running;
        self.sent.work.pop_front().or_else(|| self.sent.next_read(online))
    }

    /// The read that [`ChatModel::sent_work`] gave went out as a request, or
    /// couldn't go.
    pub fn sent_asked(&mut self, asked: Result<RequestId, NotSent>) {
        let why = match asked {
            Ok(request) => {
                if let Some(reading) = &mut self.sent.reading {
                    reading.request = Some(request);
                }
                return;
            }
            Err(NotSent::Starting) => super::ledger::STARTING,
            // The link is another server's than when the read was chosen.
            Err(NotSent::NotOffered) if self.sent.reading.as_ref().is_some_and(|reading| reading.wanted.way == Way::Small) => {
                self.sent.reading = None;
                return self.sent.thumbnails.unavailable();
            }
            Err(NotSent::Gone | NotSent::NotOffered) => super::prompt::UNSENT,
            Err(NotSent::LinkDown) => super::LINK_DOWN,
        };
        if let Some(reading) = self.sent.reading.take() {
            self.sent.read_failed(reading.wanted.reader, why.to_string(), false, false);
        }
    }

    /// Whether `request` is the read of a sent file's copy.
    pub fn reads_sent(&self, request: RequestId) -> bool {
        self.sent.reading.as_ref().is_some_and(|reading| reading.request == Some(request))
    }

    /// The next piece of a copy came for `request`, one
    /// [`ChatModel::reads_sent`] knows: up to where it was taken, when more
    /// is to come and nothing else says so. A download's is taken once it is
    /// written ([`ChatModel::sent_written`]).
    pub fn sent_piece(&mut self, request: RequestId, offset: u64, total: u64, data: Vec<u8>) -> Option<u64> {
        let reading = self.sent.reading.as_mut().filter(|reading| reading.request == Some(request))?;
        let after = offset.saturating_add(data.len() as u64);
        reading.wanted.at = after;
        let reader = reading.wanted.reader.clone();
        let last = after >= total;
        if last {
            self.sent.reading = None;
        }
        let taken = match reader {
            Reader::Image(_) | Reader::Thumbnail(_) => (!last).then_some(after),
            Reader::Download(_) => None,
        };
        self.sent.piece(reader, offset, total, data);
        taken
    }

    /// The read `request` was refused, or lost with the link.
    pub fn sent_refused(&mut self, request: RequestId, why: &ReplyError) {
        if self.reads_sent(request)
            && let Some(reading) = self.sent.reading.take()
        {
            match (why, &reading.wanted.reader) {
                (ReplyError::NoPicture(NoPicture::Undrawable, _), Reader::Thumbnail(_)) => return self.sent.thumbnails.refused(),
                (ReplyError::NoPicture(NoPicture::Unavailable, _), Reader::Thumbnail(_)) => return self.sent.thumbnails.unavailable(),
                (ReplyError::NoPicture(..) | ReplyError::Failed(_) | ReplyError::Unanswered(_), _) => {}
            }
            // The server's own words are the session's; any other are about
            // the link, and the read may do better on the next one.
            let servers = super::queue::without_session(why.text()) != why.text();
            self.sent.read_failed(reading.wanted.reader, refused(why), gone(why), gone(why) || servers);
        }
    }

    /// The session ended, or can't be followed: a read on its way may never
    /// be answered, and what it was for doesn't wait for it.
    pub(super) fn sent_unanswered(&mut self) {
        if let Some(reading) = self.sent.reading.take() {
            self.sent.read_failed(reading.wanted.reader, super::prompt::UNSENT.to_string(), false, false);
        }
    }

    /// The link is back, or a session runs: thumbnails are read again.
    pub(super) fn sent_online(&mut self) {
        self.sent.held = false;
    }

    /// Whether [`ChatModel::sent_splices`] has any entry to give.
    pub fn sent_rows_moved(&self) -> bool {
        !self.sent.redraw.is_empty()
    }

    /// The blocks to measure again since the last time, and in which list.
    pub fn sent_splices(&mut self) -> Vec<(Which, Splice)> {
        let entries = std::mem::take(&mut self.sent.redraw);
        entries
            .into_iter()
            .filter_map(|(shown, entry)| {
                let which = match shown {
                    Shown::Main => Which::Main,
                    Shown::Child(_) if shown == self.shown() => Which::Subagent,
                    Shown::Child(_) => return None,
                };
                let (block, _) = self.list_of(which).own_block(entry)?;
                Some((which, Splice { range: block..block + 1, count: 1 }))
            })
            .collect()
    }

    /// The blocks `in_view` of list `which` are drawn: the pictures among
    /// them are wanted first, then those of as many blocks on either side.
    /// Looks at those blocks alone, however long the conversation is. None
    /// `in_view` is a list that hasn't been drawn: nothing is near it.
    pub fn pictures_in_view(&mut self, which: Which, in_view: Range<usize>, looked: Looked) {
        if which != self.shown_which() {
            return;
        }
        if in_view.is_empty() {
            return self.sent.thumbnails.want(Vec::new());
        }
        let blocks = self.blocks_of(which);
        let near = in_view.len().min(50);
        let clamped = |range: Range<usize>| range.start.min(blocks.len())..range.end.min(blocks.len());
        let ranges = [in_view.clone(), in_view.end..in_view.end.saturating_add(near), in_view.start.saturating_sub(near)..in_view.start];
        let wanted = ranges
            .into_iter()
            .flat_map(|range| blocks.get(clamped(range)).unwrap_or_default())
            .filter_map(|block| {
                let BlockBody::Sent { files, .. } = &block.body else { return None };
                Some(shots(files).map(|(_, shot)| shot))
            })
            .flatten()
            .collect();
        self.sent.thumbnails.want(wanted);
        match looked {
            Looked::Moved => self.sent.held = false,
            Looked::Again => {}
        }
    }

    /// The thumbnails are read from `server` from now on.
    pub fn read_pictures_from(&mut self, server: Server) {
        self.sent.thumbnails.read_from(server);
    }

    /// How far the thumbnail of `copy` is.
    pub fn thumbnail(&self, copy: &CopyName) -> Thumbnail {
        self.sent.thumbnails.state(copy)
    }

    /// The thumbnail of `copy` was decoded, or can't be: whether its pixels
    /// are kept, and the ones whose are let go.
    pub fn thumbnail_decoded(&mut self, copy: &CopyName, drawn: bool) -> (bool, Vec<CopyName>) {
        self.sent.thumbnails.decoded(copy, drawn)
    }

    /// The open image, while the image view is open.
    pub fn image(&self) -> Option<&OpenImage> {
        self.sent.image.as_ref()
    }

    /// Opens the picture `index` of sent-files entry `entry` of the
    /// conversation shown, in place of any sheet; `false` for a file that is
    /// no picture. A request that waits doesn't keep it closed: the person
    /// chose to look, perhaps at what the request is about.
    pub fn open_image(&mut self, entry: EntryId, index: usize) -> bool {
        let Some(shot) = self.shot(entry, index) else { return false };
        self.close_sheet();
        self.set_sheet(ZoneSheet::Image { entry, index });
        let place = self.image_place(entry, index);
        self.sent.counted = self.shown_list().facts().pictures.mark();
        self.sent.seen_waiting = self.asking();
        self.sent.image = Some(OpenImage::new(shot, place));
        true
    }

    fn shot(&self, entry: EntryId, index: usize) -> Option<Shot> {
        let Entry::Sent { files, .. } = self.shown_held(entry)? else { return None };
        shots(files).find(|(own, _)| *own == index).map(|(_, shot)| shot)
    }

    /// The newest picture of the conversation shown: its entry, and its place
    /// there.
    pub fn newest_image(&self) -> Option<(EntryId, usize)> {
        let entry = self.shown_list().facts().pictures.newest()?;
        let Some(Entry::Sent { files, .. }) = self.shown_held(entry) else { return None };
        shots(files).next_back().map(|(index, _)| (entry, index))
    }

    /// The place of picture `index` of entry `entry` among those of the
    /// conversation shown, from 1, and how many there are.
    fn image_place(&self, entry: EntryId, index: usize) -> (usize, usize) {
        let (all, before) = self.shown_list().facts().pictures.place(entry);
        let own = match self.shown_held(entry) {
            Some(Entry::Sent { files, .. }) => shots(files).filter(|(own, _)| *own <= index).count(),
            Some(_) | None => 0,
        };
        (before + own, all)
    }

    /// Previous or next image, oldest first, whichever send it came in;
    /// `false` at either end, where nothing changes.
    pub fn step_image(&mut self, direction: Direction) -> bool {
        let ZoneSheet::Image { entry, index } = self.sheet() else { return false };
        let pictures = &self.shown_list().facts().pictures;
        let files = |entry: EntryId| match self.shown_held(entry) {
            Some(Entry::Sent { files, .. }) => shots(files).map(|(index, _)| index).collect(),
            Some(_) | None => Vec::new(),
        };
        let own = files(entry).into_iter();
        let next = match direction {
            Direction::Previous => own.rev().find(|own| *own < index).map(|index| (entry, index)).or_else(|| {
                let before = pictures.before(entry)?;
                Some((before, files(before).pop()?))
            }),
            Direction::Next => own.into_iter().find(|own| *own > index).map(|index| (entry, index)).or_else(|| {
                let after = pictures.after(entry)?;
                Some((after, *files(after).first()?))
            }),
        };
        next.is_some_and(|(entry, index)| self.open_image(entry, index))
    }

    /// The open image was decoded, or can't be.
    pub fn image_decoded(&mut self, copy: &CopyName, drawn: bool) {
        if let Some(image) = self.sent.image(copy)
            && image.state == ImageState::Decoding
        {
            image.state = if drawn { ImageState::Shown } else { ImageState::Failed(super::UNDRAWABLE.into()) };
        }
    }

    /// The open image after the entries changed: closed once its entry is
    /// gone, or another took its number, and otherwise at its place among
    /// those there are now.
    pub(super) fn image_follows(&mut self) {
        let (ZoneSheet::Image { entry, index }, true) = (self.sheet(), self.shown_entries().is_some()) else { return };
        let held = self.shot(entry, index);
        // A request is drawn in the conversation, which the view covers: one
        // that the person can't have seen when they opened it closes it.
        let waiting = self.asking();
        let asked = !waiting.is_subset(&self.sent.seen_waiting);
        if held.is_none() || held.as_ref() != self.sent.image.as_ref().map(|image| &image.shot) || asked {
            return self.close_sheet();
        }
        self.sent.seen_waiting = waiting;
        let mark = self.shown_list().facts().pictures.mark();
        if mark != self.sent.counted {
            let (at, of) = self.image_place(entry, index);
            self.sent.counted = mark;
            if let Some(image) = &mut self.sent.image {
                (image.at, image.of) = (at, of);
            }
        }
    }

    /// What the dump adds to a file's line: a picture's type and size, how
    /// far its thumbnail is, and whether that came small from the server, and
    /// how a press on it is going.
    pub(super) fn sent_picture_words(&self, entry: EntryId, index: usize, file: &SentFile) -> String {
        let mut words = String::new();
        if let Some(shot) = Shot::of(file) {
            let thumbnail = match self.thumbnail(&shot.copy) {
                Thumbnail::Waiting => "waiting",
                Thumbnail::Loading => "loading",
                Thumbnail::Shown => "shown",
                Thumbnail::Failed => "failed",
            };
            words = format!(
                " type={} width={} height={} thumbnail={thumbnail}",
                shot.picture.kind().name(),
                shot.picture.width(),
                shot.picture.height()
            );
            if self.sent.thumbnails.came_small(&shot.copy) {
                words.push_str(" small=yes");
            }
        }
        let pressed = |own: &SentAt| own.entry == entry && own.index == index;
        if self.sent.showing.iter().any(|showing| pressed(&showing.file.0) && matches!(showing.step, Step::Waiting(_) | Step::Downloading { .. })) {
            words.push_str(" showing=downloading");
        } else if self.sent.notes.0.iter().any(|((own, _), note)| pressed(own) && matches!(note, Note::Failed(_))) {
            words.push_str(" showing=failed");
        }
        words
    }

    /// What the image view says: the open image's file, state and place, and
    /// where Show in Folder goes.
    pub fn image_facts(&self, place: &Place) -> Option<ImageFacts> {
        let ZoneSheet::Image { entry, index } = self.sheet() else { return None };
        let image = self.sent.image.as_ref()?;
        let which = self.shown_which();
        let Some(Entry::Sent { files, .. }) = self.shown_held(entry) else { return None };
        let row = self.sent_rows(which, entry, files, place).into_iter().nth(index)?;
        let state = match &image.state {
            ImageState::Loading { progress, .. } => ImageFactState::Loading { got: progress.got, total: progress.total },
            ImageState::Decoding => ImageFactState::Decoding,
            ImageState::Shown => ImageFactState::Shown,
            ImageState::Failed(why) => ImageFactState::Failed(why.clone()),
        };
        // What Show in Folder came to: how far a download is, or why it
        // failed; what a changed original or a renamed download says.
        let note = match row.showing {
            Some(RowShowing::Failed) => row.under.clone().map(|why| (why, true)),
            Some(RowShowing::Downloading { .. }) => row.description.clone().map(|words| (words, false)),
            None => row.came_to.clone().map(|words| (words, false)),
        };
        let show = self.sent_at(which, entry, &row);
        Some(ImageFacts { tip: row.picture_tip(), name: row.name, at: image.at, of: image.of, state, show, note })
    }

    /// The items of sent-files entry `entry` of list `which`, in the order
    /// sent: a picture whose copy the server kept as a thumbnail, any other
    /// file as its row.
    pub fn sent_items(&self, which: Which, entry: EntryId, files: &SentFiles, place: &Place) -> Vec<SentItem> {
        let tiles: Vec<(usize, Shot)> = shots(files).collect();
        self.sent_rows(which, entry, files, place)
            .into_iter()
            .map(|row| match tiles.iter().find(|(own, _)| *own == row.index) {
                Some((_, shot)) => SentItem::Picture(Tile {
                    index: row.index,
                    tip: row.picture_tip(),
                    name: row.name,
                    size: (shot.picture.width(), shot.picture.height()),
                    thumbnail: self.thumbnail(&shot.copy),
                    copy: shot.copy.clone(),
                }),
                None => SentItem::File(row),
            })
            .collect()
    }

    /// The file of `row`, of entry `entry` of list `which`, when it leads to
    /// its folder.
    pub fn sent_at(&self, which: Which, entry: EntryId, row: &SentRow) -> Option<SentAt> {
        let shown = match which {
            Which::Main => Shown::Main,
            Which::Subagent => self.shown(),
        };
        row.show.clone().map(|path| SentAt { shown, entry, index: row.index, path })
    }

    /// The rows of the Show Sent File in Folder… palette: the files of the
    /// conversation shown that lead to their folder, the newest entry's
    /// first and each in the order sent. A file that was sent again is
    /// listed once, where it was sent last. A file of a remote's, whose
    /// server kept no copy, leads nowhere and is not listed.
    pub fn sent_choices(&self, place: &Place) -> Vec<SentChoice> {
        let mut choices: Vec<SentChoice> = Vec::new();
        // An agent may have sent any number, and this is on the UI thread.
        let mut listed: BTreeSet<String> = BTreeSet::new();
        for (entry, held) in self.shown_entries().unwrap_or_default().iter().rev() {
            let Entry::Sent { files, .. } = held else { continue };
            for row in rows(files, place) {
                let Some(at) = self.sent_at(self.shown_which(), *entry, &row) else { continue };
                if listed.insert(at.path.clone()) {
                    choices.push(SentChoice { name: row.name, at });
                }
            }
        }
        choices
    }

    /// A press on `at` that failed for `why`, as the tests of what a row
    /// says have one.
    #[cfg(test)]
    pub fn sent_failed(&mut self, at: SentAt, why: &str) {
        let copy = self.sent_files(&at).and_then(|files| copy_name(files, at.index));
        self.sent.showing.push(Showing { file: (at.clone(), copy), by: ShownBy::Row, step: Step::Looking });
        self.sent.fail(&at, why);
    }
}

/// The copy the server kept of the send's file `index`.
fn copy_name(files: &SentFiles, index: usize) -> Option<CopyName> {
    let looked = match files {
        SentFiles::Looked { files } => files,
        SentFiles::Looking { .. } => return None,
    };
    looked.get(index)?.kept().map(|(store, id)| CopyName { store: store.clone(), id })
}

/// The whole entry as plain text: the heading, the caption, and a line for
/// each file with its size and what is under its name, which a test reads
/// the entry as. The rows' own words are the accessible text (each
/// attachment's name and description, and the line under it), so there is
/// one set of words.
#[cfg(test)]
pub fn plain_text(caption: Option<&str>, files: &SentFiles, place: &Place) -> String {
    let mut out = heading(files);
    if let Some(caption) = caption {
        out.push('\n');
        out.push_str(caption);
    }
    for row in rows(files, place) {
        let says: Vec<String> = row.description.into_iter().chain(row.under).collect();
        out.push_str(&format!("\n{} ({})", row.name, says.join(", ")));
    }
    out
}

/// A path as a tooltip names it: on a remote with its host.
fn tip(place: &Place, path: &str) -> String {
    match place {
        Place::Here => path.to_string(),
        Place::Remote { host, home, style } => format!("{host}:{}", directory_palette::shown(path, home.as_deref(), *style)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{NotShown, Original, SentFile, SentPath};

    fn there(path: &str, real: Option<&str>, bytes: u64) -> SentFile {
        SentFile::new(
            SentPath::new(path),
            SentState::There {
                original: Original { path: real.map(str::to_string), bytes, modified: None },
                copy: Default::default(),
            },
        )
    }

    /// What `row` says beside the name, and under it.
    fn said(row: &SentRow) -> (Option<&str>, Option<&str>) {
        (row.description.as_deref(), row.under.as_deref())
    }

    fn looked(files: Vec<SentFile>) -> SentFiles {
        SentFiles::Looked { files }
    }

    fn remote(home: Option<&str>) -> Place {
        Place::Remote { host: "A8".into(), home: home.map(str::to_string), style: PathStyle::Posix }
    }

    #[test]
    fn the_heading_counts_the_files() {
        let one = looked(vec![there("/p/a.png", Some("/p/a.png"), 1)]);
        assert_eq!(heading(&one), "Sent 1 file");
        let two = looked(vec![there("/p/a.png", None, 1), there("/p/b.png", None, 2)]);
        assert_eq!(heading(&two), "Sent 2 files");
    }

    /// A file of this machine is a row with its size, and a press shows its
    /// real path, not the agent's, which may be relative or a link.
    #[test]
    fn a_local_file_shows_its_real_path_and_its_size() {
        let files = looked(vec![there("~/out/../r.pdf", Some("/home/u/r.pdf"), 2048)]);
        let rows = rows(&files, &Place::Here);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].name.as_str(), said(&rows[0])), ("r.pdf", (Some("2 KiB"), None)));
        assert_eq!(rows[0].show.as_deref(), Some("/home/u/r.pdf"));
        assert_eq!(rows[0].tip, "/home/u/r.pdf");
        assert!(!rows[0].error);
    }

    /// With no real path (it held a hidden character, or wasn't text) the
    /// file is there, and can't be shown in its folder.
    #[test]
    fn a_file_with_no_plain_real_path_has_no_press() {
        let files = looked(vec![there("/p/a.png", None, 10)]);
        let rows = rows(&files, &Place::Here);
        assert_eq!(rows[0].show, None);
        assert_eq!(said(&rows[0]), (Some("10 bytes"), None));
        assert_eq!(rows[0].tip, "/p/a.png");
    }

    /// A file that couldn't be shown says why, in the error state, and has
    /// no press, each reason in its own words.
    #[test]
    fn a_file_that_isnt_shown_says_why_and_has_no_press() {
        for why in NotShown::ALL {
            let file = SentFile::new(SentPath::new("/p/gone.png"), SentState::NotShown { why });
            let rows = rows(&looked(vec![file]), &Place::Here);
            assert_eq!((said(&rows[0]), rows[0].error, rows[0].show.clone()), ((None, Some(why.words())), true, None), "{why:?}");
        }
        assert_eq!(NotShown::Network.words(), "on another computer");
        assert_eq!(NotShown::Hidden.words(), "a hidden character in its path");
    }

    /// A remote's file names the host and the path there, with `~` for its
    /// home, and is no link: never the local file of the same path.
    #[test]
    fn a_remotes_file_names_its_host_and_path_and_is_no_link() {
        let files = looked(vec![there("/home/u/out/report.pdf", Some("/home/u/out/report.pdf"), 2048)]);
        let rows = rows(&files, &remote(Some("/home/u")));
        assert_eq!(said(&rows[0]), (Some("2 KiB"), Some("A8:~/out/report.pdf")));
        assert_eq!(rows[0].show, None, "its folder isn't on this computer");
        assert_eq!(rows[0].tip, "A8:~/out/report.pdf");
        // Before its home is known, the path as it is.
        let rows = super::rows(&files, &remote(None));
        assert_eq!(said(&rows[0]), (Some("2 KiB"), Some("A8:/home/u/out/report.pdf")));
    }

    /// What a press found is said on the row of that file alone, until it is
    /// tried again: not on the same entry of another conversation, nor on
    /// another path that came to have its number (a rewind's), and nothing
    /// is left once another log is in place.
    #[test]
    fn a_note_is_of_one_file_of_one_conversation() {
        use super::super::harness::{Zone, added, user};
        use crate::agent::transcript::{Entry, Event, ThreadId};
        let files = looked(vec![there("/p/a.png", Some("/p/a.png"), 1), there("/p/b.png", Some("/p/b.png"), 2)]);
        let entry = || added(2, Entry::Sent { caption: None, files: files.clone() });
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), entry()]);
        let at = |shown, path: &str| SentAt { shown, entry: EntryId(2), index: 0, path: path.into() };
        let said = |zone: &Zone, files: &SentFiles| {
            let rows = zone.model.sent_rows(Which::Main, EntryId(2), files, &Place::Here);
            rows.iter().map(|row| (row.under.clone(), row.error)).collect::<Vec<_>>()
        };
        let clean = vec![(None, false), (None, false)];

        let gone = "the file is gone";
        zone.model.sent_failed(at(Shown::Main, "/p/a.png"), gone);
        let splices = zone.model.sent_splices();
        assert!(matches!(&splices[..], [(Which::Main, Splice { range, count: 1 })] if range.len() == 1), "the row is drawn again: {splices:?}");
        assert_eq!(zone.model.sent_splices(), [], "once");
        assert_eq!(said(&zone, &files), [(Some(gone.to_string()), true), clean[1].clone()]);
        let row = &zone.model.sent_rows(Which::Main, EntryId(2), &files, &Place::Here)[0];
        assert_eq!((row.description.as_deref(), row.tip.as_str()), (None, "/p/a.png: the file is gone"));
        let other = looked(vec![there("/p/c.png", Some("/p/c.png"), 1), there("/p/b.png", Some("/p/b.png"), 2)]);
        assert_eq!(said(&zone, &other), clean, "another file has its number now");
        // Pressed again, and shown after all.
        zone.model.press_sent(at(Shown::Main, "/p/a.png"), &Place::Here, ShownBy::Row);
        assert_eq!(said(&zone, &files), clean, "nothing is said of it while it is tried");
        zone.model.sent_looked(&at(Shown::Main, "/p/a.png"), OriginalNow::Same, Ok(None), &Place::Here);
        zone.model.sent_shown(&at(Shown::Main, "/p/a.png"), Ok(()));
        assert_eq!(said(&zone, &files), clean);

        zone.model.sent_splices();
        zone.model.sent_failed(at(Shown::Child(ThreadId(1)), "/p/a.png"), gone);
        assert_eq!(zone.model.sent_splices(), [], "not the conversation shown");
        assert_eq!(said(&zone, &files), clean, "a subagent's entry 2 isn't this one");

        zone.model.sent_failed(at(Shown::Main, "/p/a.png"), gone);
        zone.replay(&[added(1, user("go")), entry()]);
        assert_eq!(said(&zone, &files), clean, "a new session's log");
        zone.model.sent_failed(at(Shown::Main, "/p/a.png"), gone);
        zone.feed(&[Event::Cleared { through: EntryId(2), listed: false }]);
        assert_eq!(said(&zone, &files), clean, "a cleared conversation's");
    }

    use super::super::harness::{Zone, added, user};
    use super::super::pictures::tests::{kept, store};
    use crate::agent::transcript::{Event, NotKept, SentCopy};

    const NOW: Option<(u32, u32)> = Some((640, 480));

    fn sent(id: u64, files: Vec<SentFile>) -> Event {
        added(id, Entry::Sent { caption: None, files: looked(files) })
    }

    /// A zone whose agent sent `sends`, from entry 2 on.
    fn zone_of(sends: Vec<Vec<SentFile>>) -> Zone {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go"))]);
        for (id, files) in (2..).zip(sends) {
            zone.feed(&[sent(id, files)]);
        }
        zone
    }

    /// What the image view shows: its file, and its place.
    fn view(zone: &Zone) -> Option<(u64, (usize, usize))> {
        let sheet = zone.model.sheet();
        let image = zone.model.image();
        assert_eq!(image.is_some(), matches!(sheet, ZoneSheet::Image { .. }), "{sheet:?}");
        image.map(|image| (image.shot.copy.id.0, (image.at, image.of)))
    }

    /// The spec's "Opened", "Across two sends", and "At the end": every image
    /// of the conversation, oldest first, and no other file.
    #[test]
    fn the_view_moves_through_the_images_of_every_send() {
        let text = |id| kept("/p/notes.txt", id, None);
        let mut zone = zone_of(vec![
            vec![text(1), kept("/p/a.png", 2, NOW), kept("/p/b.png", 3, NOW)],
            vec![text(4)],
            vec![there("/p/large.png", Some("/p/large.png"), 1), kept("/p/c.png", 5, NOW)],
        ]);
        assert!(!zone.model.open_image(EntryId(2), 0), "a file opens no view");
        assert!(!zone.model.open_image(EntryId(3), 0) && !zone.model.open_image(EntryId(2), 9) && !zone.model.open_image(EntryId(9), 0));
        assert_eq!(view(&zone), None);
        assert!(!zone.model.step_image(Direction::Next), "nothing is open");
        assert!(zone.model.open_image(EntryId(2), 1));
        assert_eq!(view(&zone), Some((2, (1, 3))));
        assert!(!zone.model.step_image(Direction::Previous));
        assert_eq!(view(&zone), Some((2, (1, 3))), "at the oldest");
        assert!(zone.model.step_image(Direction::Next));
        assert_eq!(view(&zone), Some((3, (2, 3))));
        assert!(zone.model.step_image(Direction::Next));
        assert_eq!(view(&zone), Some((5, (3, 3))), "another send's");
        assert!(!zone.model.step_image(Direction::Next));
        assert_eq!(view(&zone), Some((5, (3, 3))), "at the newest");
        assert!(zone.model.step_image(Direction::Previous) && zone.model.step_image(Direction::Previous));
        assert_eq!(view(&zone), Some((2, (1, 3))));
        zone.model.close_sheet();
        assert_eq!(view(&zone), None);
    }

    /// The spec's "Another image arrives", and one whose send was still being
    /// looked at.
    #[test]
    fn a_new_image_moves_the_count_and_not_the_view() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW)], vec![kept("/p/b.png", 2, NOW)]]);
        zone.model.open_image(EntryId(3), 0);
        assert_eq!(view(&zone), Some((2, (2, 2))));
        zone.feed(&[sent(4, vec![kept("/p/c.png", 3, NOW)])]);
        assert_eq!(view(&zone), Some((2, (2, 3))));
        let looking = SentFiles::Looking { files: SentPath::all(&["/p/d.png"]).unwrap() };
        zone.feed(&[added(5, Entry::Sent { caption: None, files: looking })]);
        assert_eq!(view(&zone), Some((2, (2, 3))), "it may be no image");
        zone.feed(&[Event::SentLooked { id: EntryId(5), files: vec![kept("/p/d.png", 4, NOW)] }]);
        assert_eq!(view(&zone), Some((2, (2, 4))));
        assert!(zone.model.step_image(Direction::Next));
        assert_eq!(view(&zone), Some((3, (3, 4))));
    }

    /// The spec's "Cleared", a trim, a rewind that gives the number to
    /// another file, and a reconnect, which changes nothing.
    #[test]
    fn the_view_closes_with_its_image() {
        let sends = || vec![vec![kept("/p/a.png", 1, NOW)], vec![kept("/p/b.png", 2, NOW)]];
        let mut zone = zone_of(sends());
        zone.model.open_image(EntryId(3), 0);
        zone.feed(&[Event::Trimmed { through: EntryId(2), dropped: 2 }]);
        assert_eq!(view(&zone), Some((2, (1, 1))), "another one went");
        zone.feed(&[Event::Trimmed { through: EntryId(3), dropped: 1 }]);
        assert_eq!(view(&zone), None);

        let mut zone = zone_of(sends());
        zone.model.open_image(EntryId(2), 0);
        zone.feed(&[Event::Cleared { through: EntryId(3), listed: false }]);
        assert_eq!(view(&zone), None);

        let mut zone = zone_of(sends());
        zone.model.open_image(EntryId(3), 0);
        zone.replay(&[added(1, user("go")), sent(2, vec![kept("/p/a.png", 1, NOW)]), sent(3, vec![kept("/p/b.png", 2, NOW)])]);
        assert_eq!(view(&zone), Some((2, (2, 2))), "the same session's log again");
        zone.replay(&[added(1, user("go")), sent(2, vec![kept("/p/a.png", 1, NOW)]), sent(3, vec![kept("/p/other.png", 7, NOW)])]);
        assert_eq!(view(&zone), None, "the number is another file's now");
    }

    /// Task 3.3: one overlay at a time, whichever opens.
    #[test]
    fn the_view_and_a_sheet_close_each_other() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW)]]);
        assert!(zone.model.open_image(EntryId(2), 0));
        assert!(zone.model.open_sheet(ZoneSheet::Message { entry: EntryId(1) }));
        assert_eq!(view(&zone), None);
        assert!(zone.model.open_image(EntryId(2), 0));
        assert_eq!(zone.model.sheet(), ZoneSheet::Image { entry: EntryId(2), index: 0 });
        assert!(!zone.model.open_sheet(ZoneSheet::Image { entry: EntryId(2), index: 0 }), "only `open_image` opens it");
        assert!(view(&zone).is_some());
    }

    /// The next thing to do, a read answered as asked: its id and offset.
    fn read(zone: &mut Zone, request: u64) -> Option<(u64, u64)> {
        match zone.model.sent_work() {
            Some(SentWork::Read { id, offset, purpose: _, within: None }) => {
                zone.model.sent_asked(Ok(request));
                Some((id.0, offset))
            }
            None => None,
            Some(other) => panic!("not a read: {other:?}"),
        }
    }

    fn pressed(zone: &Zone, place: &Place, entry: u64, index: usize) -> SentAt {
        let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(entry)) else { panic!("no such send") };
        let SentFiles::Looked { files } = files else { panic!("still looked at") };
        let _ = place;
        SentAt { shown: Shown::Main, entry: EntryId(entry), index, path: files[index].path.clone() }
    }

    /// Presses a file whose copy has to be downloaded.
    fn download(zone: &mut Zone, place: &Place, entry: u64, index: usize) -> SentAt {
        let at = pressed(zone, place, entry, index);
        zone.model.press_sent(at.clone(), place, ShownBy::Row);
        let original = match place {
            Place::Here => OriginalNow::Changed,
            Place::Remote { .. } => OriginalNow::Elsewhere,
        };
        let Some(SentWork::Look { at: looked, target: Some(_), .. }) = zone.model.sent_work() else { panic!("a look first") };
        assert_eq!(looked, at);
        zone.model.sent_looked(&at, original, Ok(None), place);
        at
    }

    /// The row of file `index` of entry 2, as a zone on this machine has it.
    fn row(zone: &Zone, index: usize) -> SentRow {
        let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(2)) else { panic!("no send") };
        zone.model.sent_rows(Which::Main, EntryId(2), files, &Place::Here).remove(index)
    }

    /// A press on a file that is as it was sent shows it, and the copy is
    /// never asked for.
    #[test]
    fn a_press_shows_the_original_while_it_is_the_same() {
        let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
        let at = pressed(&zone, &Place::Here, 2, 0);
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        let Some(SentWork::Look { original: Some(original), target: Some(target), .. }) = zone.model.sent_work() else { panic!("a look") };
        assert_eq!(original.path.as_deref(), Some("/p/a.txt"));
        assert_eq!((target.store, target.send, target.name.as_str()), (store('1'), SentId(1), "a.txt"));
        assert_eq!(zone.model.sent_work(), None, "a second press is nothing");
        zone.model.sent_looked(&at, OriginalNow::Same, Ok(None), &Place::Here);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Show { at: at.clone(), path: "/p/a.txt".into(), download: None }));
        zone.model.sent_shown(&at, Ok(()));
        assert_eq!((zone.model.sent_work(), row(&zone, 0).under), (None, None));
    }

    /// The spec's "The original changed": its copy comes in pieces under one
    /// read, which is told what was written, and then the download is shown.
    #[test]
    fn a_changed_original_is_downloaded_piece_by_piece() {
        let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
        let at = download(&mut zone, &Place::Here, 2, 0);
        assert_eq!(row(&zone, 0).showing, Some(RowShowing::Downloading { got: 0, total: None }));
        assert_eq!(read(&mut zone, 7), Some((1, 0)));
        assert!(zone.model.reads_sent(7) && !zone.model.reads_sent(8));
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        assert_eq!(zone.model.sent_work(), None, "a second press while it runs is nothing");
        assert_eq!(zone.model.sent_piece(7, 0, 5, vec![1, 2, 3]), None, "not taken until it is written");
        assert_eq!(row(&zone, 0).showing, Some(RowShowing::Downloading { got: 3, total: Some(5) }));
        assert_eq!(row(&zone, 0).description.as_deref(), Some("downloading\u{2026} 3 bytes of 5 bytes"));
        assert!(!zone.model.sent_splices().is_empty());
        let Some(SentWork::Write { starts: true, ends: false, remote: false, pieces, .. }) = zone.model.sent_work() else { panic!("a write") };
        assert_eq!(pieces.0, [[1, 2, 3]]);
        // One that can't follow it comes while it is written.
        zone.model.sent_piece(7, 3, 6, vec![9]);
        assert_eq!(row(&zone, 0).under.as_deref(), Some(super::super::UNREADABLE_ANSWER), "of another length");
        assert_eq!((zone.model.sent_work(), zone.model.sent_work(), zone.model.sent_work()), (Some(SentWork::Abandon), Some(SentWork::Drop(7)), None));

        let at = download(&mut zone, &Place::Here, 2, 0);
        assert_eq!(read(&mut zone, 8), Some((1, 0)));
        zone.model.sent_piece(8, 0, 5, vec![1, 2, 3]);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Write { starts: true, .. })));
        zone.model.sent_piece(8, 3, 5, vec![4]);
        assert_eq!(zone.model.sent_work(), None, "one write at a time, and no other read");
        assert_eq!(zone.model.sent_written(&at, Ok(None)), Some((8, 3)));
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Write { starts: false, ends: false, .. })));
        zone.model.sent_piece(8, 4, 5, vec![5]);
        assert!(!zone.model.reads_sent(8), "all of it came");
        assert_eq!(zone.model.sent_work(), None, "it is still written");
        assert_eq!(zone.model.sent_written(&at, Ok(None)), None);
        let Some(SentWork::Write { starts: false, ends: true, pieces, .. }) = zone.model.sent_work() else { panic!("the last write") };
        assert_eq!(pieces.0, [[5]]);
        zone.model.sent_written(&at, Ok(Some("/d/a.txt".into())));
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Show { path, download: Some(_), .. }) if path == "/d/a.txt"));
        zone.model.sent_shown(&at, Ok(()));
        let row = row(&zone, 0);
        assert_eq!((row.tip.as_str(), row.showing, row.error), ("/d/a.txt", None, false), "the tooltip names the download");
    }

    /// The spec's "Pressed again": a download that is there is shown, and
    /// nothing is fetched.
    #[test]
    fn a_download_that_is_there_is_shown_again() {
        let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
        let at = pressed(&zone, &Place::Here, 2, 0);
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        zone.model.sent_work();
        zone.model.sent_looked(&at, OriginalNow::Missing, Ok(Some("/d/a.txt".into())), &Place::Here);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Show { download: Some(_), .. })));
        assert_eq!(zone.model.sent_work(), None);
    }

    /// The spec's "The connection is lost": the row says why, nothing is left
    /// of the download, and a new press starts it over; the reconnect's
    /// replay doesn't take the words away.
    #[test]
    fn a_download_lost_with_the_link_says_so_and_is_tried_again() {
        let files = || vec![kept("/p/a.txt", 1, None), kept("/p/b.txt", 2, None)];
        let mut zone = zone_of(vec![files()]);
        let at = download(&mut zone, &Place::Here, 2, 0);
        read(&mut zone, 7);
        zone.model.sent_piece(7, 0, 5, vec![1]);
        zone.model.sent_work();
        zone.model.sent_written(&at, Ok(None));
        let why = ReplyError::Unanswered("the connection to A8 was lost".into());
        zone.model.sent_refused(7, &why);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Abandon));
        let failed = row(&zone, 0);
        assert_eq!((failed.under.as_deref(), failed.error, failed.showing), (Some("the connection to A8 was lost"), true, Some(RowShowing::Failed)));
        zone.replay(&[added(1, user("go")), sent(2, files())]);
        assert_eq!(row(&zone, 0).showing, Some(RowShowing::Failed), "the same file, by its copy");
        assert_eq!(row(&zone, 1).showing, None);

        let at = download(&mut zone, &Place::Here, 2, 0);
        assert_eq!(row(&zone, 0).showing, Some(RowShowing::Downloading { got: 0, total: None }));
        assert_eq!(zone.model.sent_work(), Some(SentWork::Read { id: SentId(1), offset: 0, purpose: ReadPurpose::Download, within: None }), "from its start");
        // The link is down when it is asked for.
        zone.model.sent_asked(Err(NotSent::LinkDown));
        assert_eq!(zone.model.sent_written(&at, Ok(None)), None, "nothing of it is written");
        assert_eq!(zone.model.sent_work(), Some(SentWork::Abandon));
        assert_eq!(row(&zone, 0).under.as_deref(), Some(super::super::LINK_DOWN));
        assert_eq!(zone.model.sent_work(), None);
    }

    /// A disk that is full, and an answer out of step.
    #[test]
    fn a_download_that_cant_be_written_says_why() {
        let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
        let at = download(&mut zone, &Place::Here, 2, 0);
        read(&mut zone, 7);
        zone.model.sent_piece(7, 0, 5, vec![1]);
        zone.model.sent_work();
        zone.model.sent_written(&at, Err("the disk is full".into()));
        assert_eq!(row(&zone, 0).under.as_deref(), Some("the disk is full"));
        assert_eq!((zone.model.sent_work(), zone.model.sent_work()), (Some(SentWork::Abandon), Some(SentWork::Drop(7))));
        assert_eq!(zone.model.sent_work(), None);
        download(&mut zone, &Place::Here, 2, 0);
        read(&mut zone, 8);
        zone.model.sent_piece(8, 1, 5, vec![1]);
        assert_eq!(row(&zone, 0).under.as_deref(), Some(super::super::UNREADABLE_ANSWER));
    }

    /// One download at a time, in the order pressed, and what fails doesn't
    /// hold up the next.
    #[test]
    fn downloads_wait_for_each_other() {
        let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None), kept("/p/b.txt", 2, None)]]);
        download(&mut zone, &Place::Here, 2, 1);
        assert_eq!(read(&mut zone, 7), Some((2, 0)));
        download(&mut zone, &Place::Here, 2, 0);
        assert_eq!(zone.model.sent_work(), None);
        assert_eq!(row(&zone, 0).showing, Some(RowShowing::Downloading { got: 0, total: None }), "its turn comes");
        zone.model.sent_refused(7, &"session 3: the core is ill".into());
        assert_eq!(row(&zone, 1).under.as_deref(), Some("the core is ill"));
        assert_eq!(zone.model.sent_work(), Some(SentWork::Abandon));
        assert_eq!(read(&mut zone, 8), Some((1, 0)));
    }

    /// The spec's "Gone since", for each reason there is no copy, and what
    /// the palette says of it.
    #[test]
    fn a_file_that_is_nowhere_says_why() {
        for why in NotKept::ALL {
            let mut file = kept("/p/a.txt", 1, None);
            let SentState::There { copy, .. } = &mut file.state else { panic!() };
            *copy = SentCopy::NotKept { why };
            let mut zone = zone_of(vec![vec![file]]);
            let at = pressed(&zone, &Place::Here, 2, 0);
            zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Palette);
            assert!(matches!(zone.model.sent_work(), Some(SentWork::Look { target: None, .. })));
            zone.model.sent_looked(&at, OriginalNow::Missing, Ok(None), &Place::Here);
            let words = downloads::not_kept(why);
            assert_eq!(row(&zone, 0).under.as_deref(), Some(words));
            assert_eq!(zone.model.sent_work(), Some(SentWork::Say(format!("couldn't show /p/a.txt in its folder: {words}"))));
        }
    }

    /// The spec's changed original with no copy: shown as it is, its row
    /// saying so. Also when the copy turns out to be gone only as it is read.
    #[test]
    fn a_changed_original_with_no_copy_is_shown_as_it_is() {
        let gone: ReplyError = "session 3: sent file 1 is no longer kept".into();
        let mut zone = zone_of(vec![vec![there("/p/a.txt", Some("/p/a.txt"), 1), kept("/p/b.txt", 1, None), kept("/p/c.txt", 2, None)]]);
        let at = pressed(&zone, &Place::Here, 2, 0);
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        zone.model.sent_work();
        zone.model.sent_looked(&at, OriginalNow::Changed, Ok(None), &Place::Here);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Show { path, download: None, .. }) if path == "/p/a.txt"));
        zone.model.sent_shown(&at, Ok(()));
        let changed = row(&zone, 0);
        assert_eq!((changed.under.as_deref(), changed.error, changed.showing), (Some(CHANGED), false, None));

        let at = download(&mut zone, &Place::Here, 2, 1);
        read(&mut zone, 7);
        zone.model.sent_refused(7, &gone);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Abandon));
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Show { path, download: None, .. }) if path == "/p/b.txt"));
        zone.model.sent_shown(&at, Ok(()));
        assert_eq!(row(&zone, 1).under.as_deref(), Some(CHANGED));

        // Nothing at the original's path: neither is there.
        let at = pressed(&zone, &Place::Here, 2, 2);
        zone.model.press_sent(at.clone(), &Place::Here, ShownBy::Row);
        zone.model.sent_work();
        zone.model.sent_looked(&at, OriginalNow::Missing, Ok(None), &Place::Here);
        read(&mut zone, 8);
        zone.model.sent_refused(8, &gone);
        assert_eq!(row(&zone, 2).under.as_deref(), Some("no longer kept"));
    }

    /// The spec's "From a remote": the original isn't looked for here, and
    /// the download is marked as from another computer.
    #[test]
    fn a_remotes_file_is_always_a_download() {
        let place = remote(Some("/home/u"));
        let mut zone = zone_of(vec![vec![kept("/home/u/report.pdf", 1, None)]]);
        let at = pressed(&zone, &place, 2, 0);
        zone.model.press_sent(at.clone(), &place, ShownBy::Row);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Look { original: None, target: Some(_), .. })));
        zone.model.sent_looked(&at, OriginalNow::Elsewhere, Ok(None), &place);
        read(&mut zone, 7);
        zone.model.sent_piece(7, 0, 1, vec![1]);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Write { remote: true, starts: true, ends: true, .. })));
        // A folder that can't be used.
        let mut zone = zone_of(vec![vec![kept("/home/u/report.pdf", 1, None)]]);
        zone.model.press_sent(at.clone(), &place, ShownBy::Palette);
        zone.model.sent_work();
        zone.model.sent_looked(&at, OriginalNow::Elsewhere, Err("it is a link".into()), &place);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Say(why)) if why.ends_with("it is a link")));
    }

    /// A remote's file whose copy the server kept is a link like a local one:
    /// a press downloads it, and its tip says where it was on the remote.
    #[test]
    fn a_remotes_file_with_a_kept_copy_is_a_link() {
        let place = remote(Some("/home/u"));
        let zone = zone_of(vec![vec![kept("/home/u/out/report.pdf", 1, None)]]);
        let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(2)) else { panic!("no send") };
        let rows = zone.model.sent_rows(Which::Main, EntryId(2), files, &place);
        assert!(rows[0].show.is_some(), "a press leads to the downloaded file");
        assert_eq!(rows[0].tip, "A8:~/out/report.pdf");
        assert_eq!(rows[0].under.as_deref(), Some("A8:~/out/report.pdf"));
    }

    /// A download whose name was changed (a shell file saved as text) says
    /// the name it was saved under; one saved as it was sent says nothing.
    #[test]
    fn a_download_saved_under_another_name_says_so() {
        let place = remote(Some("/home/u"));
        let mut zone = zone_of(vec![vec![kept("/home/u/Doc.lnk", 1, None), kept("/home/u/b.txt", 2, None)]]);
        for (index, saved, says) in [(0, "/d/Doc.lnk.txt", Some("saved as Doc.lnk.txt")), (1, "/d/b.txt", None)] {
            let at = download(&mut zone, &place, 2, index);
            read(&mut zone, 10 + index as u64);
            zone.model.sent_piece(10 + index as u64, 0, 1, vec![1]);
            zone.model.sent_work();
            zone.model.sent_written(&at, Ok(Some(saved.into())));
            zone.model.sent_work();
            zone.model.sent_shown(&at, Ok(()));
            let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(2)) else { panic!("no send") };
            let rows = zone.model.sent_rows(Which::Main, EntryId(2), files, &place);
            assert_eq!(rows[index].tip, saved);
            let under = rows[index].under.clone().unwrap_or_default();
            match says {
                Some(says) => assert!(under.ends_with(says), "{under:?}"),
                None => assert!(!under.contains(SAVED_AS), "{under:?}"),
            }
        }
    }

    /// A picture has no line for where it is, so its tooltip, on the tile and
    /// on the view's name, has its whole name, its path and its remote, and
    /// then what a press came to: two files of one name can be told apart.
    #[test]
    fn a_pictures_tooltip_says_where_it_was_sent_from() {
        let long = format!("{}.png", "chart".repeat(30));
        let tips = |zone: &Zone, place: &Place| {
            let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(2)) else { panic!("no send") };
            let items = zone.model.sent_items(Which::Main, EntryId(2), files, place);
            items.into_iter().map(|item| if let SentItem::Picture(tile) = item { tile.tip } else { panic!("a tile") }).collect::<Vec<_>>()
        };
        let sends = || vec![vec![kept("/home/u/a/chart.png", 1, NOW), kept(&format!("/home/u/b/{long}"), 2, NOW)]];
        let mut zone = zone_of(sends());
        assert_eq!(tips(&zone, &Place::Here), ["chart.png\n/home/u/a/chart.png".to_string(), format!("{long}\n/home/u/b/{long}")]);
        let place = remote(Some("/home/u"));
        assert_eq!(tips(&zone, &place)[0], "chart.png\nA8:~/a/chart.png");
        assert!(zone.model.open_image(EntryId(2), 0));
        assert_eq!(zone.model.image_facts(&place).map(|facts| facts.tip), Some(tips(&zone, &place)[0].clone()));

        let at = pressed(&zone, &place, 2, 0);
        zone.model.sent_failed(at.clone(), "no longer kept");
        assert_eq!(tips(&zone, &place)[0], "chart.png\nA8:~/a/chart.png\nno longer kept");
        zone.model.press_sent(at.clone(), &place, ShownBy::Row);
        zone.model.sent_looked(&at, OriginalNow::Elsewhere, Ok(Some("/d/chart.png".into())), &place);
        zone.model.sent_shown(&at, Ok(()));
        assert_eq!(tips(&zone, &place)[0], "chart.png\nA8:~/a/chart.png\ndownloaded to /d/chart.png");
        assert_eq!(zone.model.image_facts(&place).map(|facts| facts.note), Some(None), "it has its own name");
    }

    /// A send of pictures says `images`, any other `files`, and its
    /// pictures are tiles of their own size, in the order sent between rows.
    #[test]
    fn pictures_are_tiles_and_the_heading_counts_images() {
        let place = Place::Here;
        let zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW), kept("/p/b.txt", 2, None), kept("/p/c.png", 3, Some((9, 16)))], vec![kept("/p/d.png", 4, NOW)]]);
        let items = |entry: u64| {
            let Some(Entry::Sent { files, .. }) = zone.model.held(EntryId(entry)) else { panic!("no send") };
            (heading(files), zone.model.sent_items(Which::Main, EntryId(entry), files, &place))
        };
        let (heading, mixed) = items(2);
        assert_eq!(heading, "Sent 3 files");
        let shape: Vec<_> = mixed
            .iter()
            .map(|item| match item {
                SentItem::Picture(tile) => (tile.index, tile.name.as_str(), tile.size),
                SentItem::File(row) => (row.index, row.name.as_str(), (0, 0)),
            })
            .collect();
        assert_eq!(shape, [(0, "a.png", (640, 480)), (1, "b.txt", (0, 0)), (2, "c.png", (9, 16))]);
        let (heading, only) = items(3);
        assert_eq!((heading.as_str(), only.len()), ("Sent 1 image", 1));
    }

    /// What the image view says: the file, its place, how much has come, and
    /// where Show in Folder goes, which stays when the picture can't be
    /// shown.
    #[test]
    fn the_image_view_says_its_file_its_place_and_where_show_in_folder_goes() {
        let place = Place::Here;
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW), kept("/p/b.png", 2, NOW)]]);
        assert_eq!(zone.model.image_facts(&place), None, "closed");
        assert!(zone.model.open_image(EntryId(2), 1));
        let facts = zone.model.image_facts(&place).expect("open");
        assert_eq!((facts.name.as_str(), facts.at, facts.of), ("b.png", 2, 2));
        assert_eq!(facts.state, ImageFactState::Loading { got: 0, total: None });
        assert_eq!(facts.show.map(|at| (at.entry, at.index, at.path)), Some((EntryId(2), 1, "/p/b.png".to_string())));
        read(&mut zone, 5);
        assert_eq!(zone.model.sent_piece(5, 0, 4, vec![0, 0]), Some(2), "taken at once");
        assert_eq!(zone.model.image_facts(&place).map(|facts| facts.state), Some(ImageFactState::Loading { got: 2, total: Some(4) }));
        zone.model.sent_refused(5, &ReplyError::Failed("the copy is no longer kept".into()));
        let facts = zone.model.image_facts(&place).expect("still open");
        assert!(matches!(facts.state, ImageFactState::Failed(_)), "{facts:?}");
        assert!(facts.show.is_some(), "Show in Folder stays");
    }

    /// "Opened while a request waits": a press opens the view then too, what
    /// already waited doesn't close it, whatever else arrives, and a request
    /// that comes after does.
    #[test]
    fn a_picture_opens_while_a_request_waits_and_the_next_request_closes_it() {
        use super::super::harness::{permission, question};
        use crate::agent::test_support::agent;
        let sends = || [added(1, user("go")), sent(2, vec![kept("/p/a.png", 1, NOW), kept("/p/b.png", 2, NOW)]), added(3, permission("Run a command"))];
        let mut zone = Zone::ready();
        zone.feed(&sends());
        assert!(!zone.model.asking().is_empty());
        assert!(zone.model.open_image(EntryId(2), 0), "the person chose to look");
        zone.feed(&[added(4, agent("meanwhile"))]);
        assert_eq!(view(&zone), Some((1, (1, 2))), "the same request still waits");
        assert!(zone.model.step_image(Direction::Next));
        zone.replay(&sends());
        assert_eq!(view(&zone), Some((2, (2, 2))), "a reconnect brings the same one");
        zone.feed(&[added(4, question(None, "Which one?"))]);
        assert_eq!(view(&zone), None, "this one is new");
    }

    /// Whatever the shown conversation would show that waits for the
    /// person closes the open view when it arrives, the subagent's request
    /// that the main conversation shows included.
    #[test]
    fn every_kind_of_request_that_arrives_closes_the_image_view() {
        use super::super::harness::{added, permission, question, turn};
        use crate::agent::transcript::{Ask, Child, ChildState, PermissionKind, PermissionOption, ThreadId, TurnState};
        let open = |zone: &mut Zone| {
            assert!(zone.model.open_image(EntryId(2), 0));
            assert!(view(zone).is_some());
        };
        let subagent = Event::Child {
            child: Child { thread: ThreadId(1), parent: None, name: "Explore".into(), task: String::new(), call: None, state: ChildState::Running },
        };
        let asked = Event::Asked(Box::new(Ask {
            thread: ThreadId(1),
            entry: EntryId(3),
            request: Entry::Permission {
                call: Some("c1".into()),
                title: "npm test".into(),
                description: None,
                asks: None,
                options: vec![PermissionOption { id: "allow".into(), name: "Allow".into(), kind: PermissionKind::AllowOnce, cut: false }],
                outcome: None,
            },
            call: None,
        }));
        // A subagent's, shown in the main conversation, and then settled.
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW)]]);
        zone.feed(&[subagent]);
        open(&mut zone);
        zone.feed(&[asked]);
        assert_eq!(view(&zone), None, "a subagent's request is not hidden");
        assert!(!zone.model.asking().is_empty());
        zone.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(3) }]);
        assert!(zone.model.asking().is_empty());
        open(&mut zone);
        // One of the main conversation's own.
        zone.feed(&[turn(TurnState::Blocked), added(3, permission("Run a command"))]);
        assert_eq!(view(&zone), None, "the conversation's own request");
        // A question.
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW)]]);
        open(&mut zone);
        zone.feed(&[added(3, question(None, "Which one?"))]);
        assert_eq!(view(&zone), None, "a question");
        assert!(!zone.model.asking().is_empty());
    }

    /// The dump's `--- sent` line adds a picture's type, size and
    /// thumbnail, and `--- image-view` says the view.
    #[test]
    fn the_dump_says_the_pictures_and_the_view() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW), kept("/p/b.txt", 2, None)]]);
        let words = |zone: &Zone, index: usize| {
            let Some(Entry::Sent { files: SentFiles::Looked { files }, .. }) = zone.model.held(EntryId(2)) else { panic!("no send") };
            zone.model.sent_picture_words(EntryId(2), index, &files[index])
        };
        assert_eq!(words(&zone, 0), " type=png width=640 height=480 thumbnail=waiting");
        assert_eq!(words(&zone, 1), "");
        assert!(zone.model.open_image(EntryId(2), 0));
        let line = super::super::dump::image_view_line(&zone.model);
        assert_eq!(line, "--- image-view entry=2 index=0 at=1 of=1 state=loading name=\"a.png\"\n");
    }

    /// The open image is read ahead of a download, and that ahead of
    /// thumbnails, one read at a time: the one that waits is dropped, and
    /// goes on later from where it was.
    #[test]
    fn the_open_image_is_read_first_then_a_download_then_thumbnails() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW), kept("/p/b.txt", 2, None), kept("/p/c.png", 3, NOW)]]);
        let blocks = zone.model.blocks_of(Which::Main).len();
        zone.model.pictures_in_view(Which::Main, 0..blocks, Looked::Moved);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Read { id: SentId(1), offset: 0, purpose: ReadPurpose::Thumbnail, within: None }));
        zone.model.sent_asked(Ok(1));
        assert_eq!((zone.model.sent_piece(1, 0, 9, vec![0]), zone.model.sent_work()), (Some(1), None), "more of it comes");
        let at = download(&mut zone, &Place::Here, 2, 1);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Drop(1)));
        assert_eq!(zone.model.sent_piece(1, 1, 9, vec![0]), None, "a late piece of it is nothing");
        assert_eq!(zone.model.sent_work(), Some(SentWork::Read { id: SentId(2), offset: 0, purpose: ReadPurpose::Download, within: None }));
        zone.model.sent_asked(Ok(2));
        zone.model.sent_piece(2, 0, 3, vec![7]);
        let write = zone.model.sent_work();
        assert!(matches!(write, Some(SentWork::Write { starts: true, .. })), "{write:?}");
        assert!(zone.model.open_image(EntryId(2), 2));
        assert_eq!(zone.model.sent_work(), Some(SentWork::Drop(2)));
        assert_eq!(zone.model.sent_work(), Some(SentWork::Read { id: SentId(3), offset: 0, purpose: ReadPurpose::Shown, within: None }));
        zone.model.sent_asked(Ok(3));
        assert_eq!(zone.model.sent_piece(3, 0, 2, vec![0]), Some(1));
        assert_eq!(zone.model.sent_work(), None, "until it is here");
        assert_eq!(zone.model.sent_piece(3, 1, 2, vec![0]), None, "that was the last");
        let Some(SentWork::Image { shot, pieces }) = zone.model.sent_work() else { panic!("to be decoded") };
        assert_eq!((shot.copy.id, pieces.0.concat()), (SentId(3), vec![0, 0]));
        assert_eq!(zone.model.sent_work(), None, "what came of the download is still written");
        assert_eq!(zone.model.sent_written(&at, Ok(None)), None, "its read was dropped");
        assert_eq!(read(&mut zone, 4), Some((2, 1)), "then the download, from where it was");
        zone.model.sent_piece(4, 1, 3, vec![8, 9]);
        let Some(SentWork::Write { starts: false, ends: true, pieces, .. }) = zone.model.sent_work() else { panic!("the rest") };
        assert_eq!(pieces.0, [[8, 9]]);
        assert_eq!(zone.model.sent_work(), None, "no thumbnail before it is written");
        zone.model.sent_written(&at, Ok(Some("/d/b.txt".into())));
        zone.model.sent_work();
        assert_eq!(read(&mut zone, 5), Some((1, 1)), "the thumbnail goes on where it was");
        zone.model.image_decoded(&shot.copy, true);
        assert_eq!(zone.model.image().map(|image| image.state.clone()), Some(ImageState::Shown));
    }

    /// `agents-small-thumbnails`: on a remote that makes them, a large
    /// picture's thumbnail is asked for small, and the picture itself only
    /// when it is opened or downloaded. Each refusal does what it says.
    #[test]
    fn a_remotes_thumbnail_is_asked_for_small_and_the_image_whole() {
        let large = |path: &str, id: u64| {
            let mut file = kept(path, id, NOW);
            let SentState::There { original, .. } = &mut file.state else { panic!("{file:?}") };
            original.bytes = 3_000_000;
            file
        };
        let files = (1..=4).map(|id| large(&format!("/p/{id}.png"), id)).collect();
        let mut zone = zone_of(vec![files]);
        zone.model.read_pictures_from(Server { remote: true, makes_small: true });
        let blocks = zone.model.blocks_of(Which::Main).len();
        zone.model.pictures_in_view(Which::Main, 0..blocks, Looked::Moved);
        let small = |id| Some(SentWork::Read { id: SentId(id), offset: 0, purpose: ReadPurpose::Thumbnail, within: Some(THUMBNAIL_WITHIN) });
        let whole = |id, purpose| Some(SentWork::Read { id: SentId(id), offset: 0, purpose, within: None });
        assert_eq!(zone.model.sent_work(), small(1));
        zone.model.sent_asked(Ok(1));
        zone.model.sent_refused(1, &ReplyError::NoPicture(NoPicture::Undrawable, "session 1: it isn't drawn".into()));
        let state = |zone: &Zone, id| zone.model.thumbnail(&CopyName { store: store('1'), id: SentId(id) });
        assert_eq!(state(&zone, 1), Thumbnail::Failed, "the icon, and the image isn't read for it");

        assert_eq!(zone.model.sent_work(), small(2));
        zone.model.sent_asked(Ok(2));
        zone.model.sent_refused(2, &ReplyError::NoPicture(NoPicture::Unavailable, "session 1: not now".into()));
        assert_eq!(zone.model.sent_work(), whole(2, ReadPurpose::Thumbnail), "the server couldn't try");
        zone.model.sent_asked(Ok(3));
        zone.model.sent_refused(3, &"session 1: sent file 2 is no longer kept".into());

        assert_eq!(zone.model.sent_work(), small(3));
        zone.model.sent_asked(Err(NotSent::NotOffered));
        assert_eq!(zone.model.sent_work(), whole(3, ReadPurpose::Thumbnail), "another server by now");
        zone.model.sent_asked(Ok(4));
        assert!(zone.model.open_image(EntryId(2), 3));
        assert_eq!(zone.model.sent_work(), Some(SentWork::Drop(4)));
        assert_eq!(zone.model.sent_work(), whole(4, ReadPurpose::Shown));
    }

    /// An image closed half read and opened again is read from its first
    /// byte: the read on its way is of another place in it. And the spec's
    /// "Scrolled past": a thumbnail that isn't wanted is dropped.
    #[test]
    fn a_read_that_isnt_wanted_any_more_is_dropped() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW)]]);
        zone.model.open_image(EntryId(2), 0);
        assert_eq!(read(&mut zone, 1), Some((1, 0)));
        zone.model.sent_piece(1, 0, 9, vec![0]);
        zone.model.close_sheet();
        zone.model.open_image(EntryId(2), 0);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Drop(1)));
        assert_eq!(read(&mut zone, 2), Some((1, 0)));
        zone.model.close_sheet();
        assert_eq!((zone.model.sent_work(), zone.model.sent_work()), (Some(SentWork::Drop(2)), None));

        let blocks = zone.model.blocks_of(Which::Main).len();
        zone.model.pictures_in_view(Which::Main, 0..blocks, Looked::Moved);
        assert_eq!(read(&mut zone, 3), Some((1, 0)));
        zone.model.pictures_in_view(Which::Main, 0..0, Looked::Moved);
        assert_eq!((zone.model.sent_work(), zone.model.sent_work()), (Some(SentWork::Drop(3)), None));
    }

    /// The spec's "No longer kept" in the view, and one that can't be drawn;
    /// a late answer for one that was closed is nothing.
    #[test]
    fn the_view_says_what_is_wrong_with_its_image() {
        let mut zone = zone_of(vec![vec![kept("/p/a.png", 1, NOW), kept("/p/b.png", 2, NOW)]]);
        let state = |zone: &Zone| zone.model.image().map(|image| image.state.clone());
        zone.model.open_image(EntryId(2), 0);
        read(&mut zone, 1);
        zone.model.sent_refused(1, &"session 3: sent file 1 is no longer kept".into());
        assert_eq!(state(&zone), Some(ImageState::Failed("no longer kept".into())));
        assert_eq!(zone.model.sent_work(), None, "it isn't asked for again by itself");

        zone.model.step_image(Direction::Next);
        read(&mut zone, 2);
        zone.model.sent_piece(2, 0, 1, vec![0]);
        let Some(SentWork::Image { shot, .. }) = zone.model.sent_work() else { panic!("to be decoded") };
        zone.model.image_decoded(&shot.copy, false);
        assert_eq!(state(&zone), Some(ImageState::Failed(super::super::UNDRAWABLE.into())));

        zone.model.open_image(EntryId(2), 0);
        read(&mut zone, 3);
        zone.model.step_image(Direction::Next);
        assert_eq!(zone.model.sent_work(), Some(SentWork::Drop(3)));
        zone.model.sent_piece(3, 0, 1, vec![0]);
        assert_eq!(read(&mut zone, 4), Some((2, 0)), "the closed one's piece is dropped");
    }

    /// Thumbnails of the blocks near the view alone are read, only while the
    /// link is up, and one that was lost with it is read again after.
    #[test]
    fn thumbnails_are_read_near_the_view_while_the_link_is_up() {
        let mut zone = zone_of((1..=40).map(|id| vec![kept("/p/a.png", id, NOW)]).collect());
        assert_eq!(zone.model.sent_work(), None, "the spec's `Not fetched out of view`");
        // Entry 2 is block 1, so block 20 is copy 20.
        zone.model.pictures_in_view(Which::Main, 20..22, Looked::Moved);
        let order: Vec<u64> = std::iter::from_fn(|| {
            let (id, _) = read(&mut zone, 1)?;
            zone.model.sent_piece(1, 0, 1, vec![0]);
            let Some(SentWork::Thumbnail { shot, .. }) = zone.model.sent_work() else { panic!("to be decoded") };
            zone.model.thumbnail_decoded(&shot.copy, true);
            Some(id)
        })
        .collect();
        assert_eq!(order, [20, 21, 22, 23, 18, 19], "in view, then below, then above");

        zone.model.pictures_in_view(Which::Main, 5..6, Looked::Moved);
        assert_eq!(read(&mut zone, 2), Some((5, 0)));
        zone.model.set_link(Link::Reconnecting);
        zone.model.sent_refused(2, &ReplyError::Unanswered("lost".into()));
        assert_eq!(zone.model.sent_work(), None);
        zone.model.set_link(Link::Up);
        assert_eq!(read(&mut zone, 3), Some((5, 0)));
        // One that can't even go isn't tried over and over.
        zone.model.sent_refused(3, &ReplyError::Unanswered("lost".into()));
        assert_eq!(zone.model.sent_work(), None);
        zone.model.pictures_in_view(Which::Main, 5..6, Looked::Moved);
        assert!(matches!(zone.model.sent_work(), Some(SentWork::Read { .. })));
        zone.model.sent_asked(Err(NotSent::Gone));
        assert_eq!(zone.model.sent_work(), None);
        zone.model.pictures_in_view(Which::Main, 5..6, Looked::Moved);
        assert_eq!(read(&mut zone, 4), Some((5, 0)));
        zone.model.sent_refused(4, &"session 3: sent file 5 is no longer kept".into());
        assert_eq!(zone.model.thumbnail(&CopyName { store: store('1'), id: SentId(5) }), Thumbnail::Failed);
        // A view that says more blocks than there are.
        zone.model.pictures_in_view(Which::Main, 39..usize::MAX, Looked::Moved);
        zone.model.pictures_in_view(Which::Subagent, 0..5, Looked::Moved);
    }

    /// A session that ends with a read on its way: the download says so, and
    /// doesn't wait for an answer that may never come.
    #[test]
    fn a_download_ends_with_its_session() {
        for ends in [ChatModel::ended, |model: &mut ChatModel| model.lost("gone"), |model: &mut ChatModel| model.broken("odd")] {
            let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
            download(&mut zone, &Place::Here, 2, 0);
            read(&mut zone, 7);
            ends(&mut zone.model);
            assert_eq!(zone.model.sent_work(), Some(SentWork::Abandon));
            assert_eq!(row(&zone, 0).showing, Some(RowShowing::Failed));
            assert_eq!(zone.model.sent_work(), None);
        }
    }

    /// A clear, or the zone's agent in a new session, ends what was on its
    /// way: nothing of it is answered any more.
    #[test]
    fn a_new_conversation_ends_what_was_on_its_way() {
        for renewed in [false, true] {
            let mut zone = zone_of(vec![vec![kept("/p/a.txt", 1, None)]]);
            let at = download(&mut zone, &Place::Here, 2, 0);
            read(&mut zone, 7);
            if renewed {
                zone.model.respawning();
            } else {
                zone.feed(&[Event::Cleared { through: EntryId(2), listed: false }]);
            }
            assert_eq!((zone.model.sent_work(), zone.model.sent_work()), (Some(SentWork::Abandon), Some(SentWork::Drop(7))));
            assert!(!zone.model.reads_sent(7));
            zone.model.sent_piece(7, 0, 1, vec![1]);
            zone.model.sent_written(&at, Ok(Some("/d/a.txt".into())));
            zone.model.sent_shown(&at, Ok(()));
            assert_eq!(zone.model.sent_work(), None, "{renewed}");
        }
    }

    #[test]
    fn a_caption_of_many_lines_is_cut_and_says_how_many_are_left() {
        assert_eq!(caption("Before\nand after"), ("Before\nand after", 0));
        let lines = |count: usize| (0..count).map(|n| n.to_string()).collect::<Vec<_>>().join("\r\n");
        assert_eq!(caption(&lines(20)), (lines(20).as_str(), 0));
        assert_eq!(caption(&lines(23)), (lines(20).as_str(), 3));
        let breaks = format!("a{}b", "\n".repeat(2046));
        assert_eq!(caption(&breaks), ("a", 2027));
    }

    /// The palette's rows: the files that lead somewhere, the newest entry's
    /// first, one that was sent twice where it was sent last; none of a
    /// remote's, and none of the main conversation's while a subagent's
    /// shows.
    #[test]
    fn the_palette_lists_the_shown_conversations_files_newest_first() {
        use super::super::harness::{Zone, added, user};
        use crate::agent::transcript::{Child, ChildState, Event, ThreadId};
        let file = |path: &str| there(path, Some(path), 1);
        let sent = |id, files| added(id, Entry::Sent { caption: None, files });
        let gone = SentFile::new(SentPath::new("/p/gone.png"), SentState::NotShown { why: NotShown::Missing });
        let looking = SentFiles::Looking { files: SentPath::all(&["/p/new.png"]).unwrap() };
        let mut zone = Zone::ready();
        assert_eq!(zone.model.sent_choices(&Place::Here), []);
        zone.feed(&[
            added(1, user("go")),
            sent(2, looked(vec![file("/p/a.png"), file("/p/b.png")])),
            sent(3, looked(vec![gone, there("/p/hidden.png", None, 1), file("/q/a.png"), file("/p/b.png")])),
            sent(4, looking),
        ]);
        let listed = |zone: &Zone, place: &Place| -> Vec<(String, u64, usize, String)> {
            let choices = zone.model.sent_choices(place).into_iter();
            choices.map(|SentChoice { name, at }| (name, at.entry.0, at.index, at.path)).collect()
        };
        let row = |name: &str, entry, index, path: &str| (name.to_string(), entry, index, path.to_string());
        let here = [row("a.png", 3, 2, "/q/a.png"), row("b.png", 3, 3, "/p/b.png"), row("a.png", 2, 0, "/p/a.png")];
        assert_eq!(listed(&zone, &Place::Here), here);
        assert_eq!(listed(&zone, &remote(None)), []);

        let child = Child {
            thread: ThreadId(1),
            parent: None,
            name: "explorer".into(),
            task: String::new(),
            call: None,
            state: ChildState::Running,
        };
        zone.feed(&[Event::Child { child }]);
        zone.model.show(Shown::Child(ThreadId(1)));
        assert_eq!(listed(&zone, &Place::Here), [], "its page hasn't come");
    }

    /// Files still being looked at show by their names alone, with no press.
    #[test]
    fn files_still_looked_at_show_their_names() {
        let files = SentFiles::Looking { files: SentPath::all(&["/p/a.png", "/p/b.png"]).unwrap() };
        let rows = rows(&files, &Place::Here);
        assert_eq!(rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["a.png", "b.png"]);
        assert!(rows.iter().all(|row| said(row) == (Some(LOOKING), None) && row.show.is_none() && !row.error));
        assert_eq!(plain_text(None, &files, &Place::Here), "Sent 2 files\na.png (looking\u{2026})\nb.png (looking\u{2026})");
    }

    /// The plain text, the caption and the rows say the same words.
    #[test]
    fn the_plain_text_holds_the_heading_the_caption_and_each_row() {
        let files = looked(vec![there("/p/a.png", Some("/p/a.png"), 2048), SentFile::new(SentPath::new("/p/b.png"), SentState::NotShown { why: NotShown::Missing })]);
        assert_eq!(plain_text(Some("Before and after"), &files, &Place::Here), "Sent 2 files\nBefore and after\na.png (2 KiB)\nb.png (not found)");
    }

    /// An agent's name is made safe before it gets here, and nothing here
    /// puts it anywhere else than as text: a name that looks like markup or
    /// a path stays what it is.
    #[test]
    fn a_names_words_are_the_entrys_and_nothing_more() {
        let name = "a [x](evil) `b` *c* \u{fffd}.png";
        let files = looked(vec![there(&format!("/p/{name}"), Some("/p/real.png"), 1)]);
        let rows = rows(&files, &Place::Here);
        assert_eq!(rows[0].name, name);
        assert_eq!(rows[0].show.as_deref(), Some("/p/real.png"));
    }
}
