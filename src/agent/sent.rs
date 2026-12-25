//! What an agent zone does about the files its agent sent (OpenSpec changes
//! `agents-mcp-server`, decision 14, and `agents-sent-files`, decisions 7 and
//! 8): it takes from the model what there is to do ([`SentWork`]), does the
//! slow part of it on the background executor (`process R13`), and tells the
//! model how it went. The decisions are `model::sent`'s,
//! `model::downloads`', and `model::pictures`'; writing is
//! [`crate::downloads`]' and decoding [`super::pictures`]'.
//!
//! Everything on its way is a task of the zone's, so it ends with the zone:
//! a download that is dropped removes what it wrote.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{Context, RenderImage, Task};

use super::model::downloads::{self as names, OriginalNow, Target};
use super::model::pictures::{CopyName, IMAGE_EDGE, Pieces, Server, THUMBNAIL_EDGE};
use super::model::sent::{Looked, SentAt, SentWork, ShownBy};
use super::model::{Due, UNDRAWABLE, Which};
use super::pictures::{self, DecodeLine};
use super::transcript::Original;
use super::{Agent, AttachNotice};
use crate::downloads::{self, Download, From, SessionsDir, Spot};
use crate::links::{self, Gone, OpenError};
use crate::settings::Settings;

/// What a zone holds of its sent files: what is on its way, and the pixels of
/// the pictures that the model keeps the names of.
#[derive(Default)]
pub(super) struct SentTasks {
    /// The download between two pieces.
    download: Option<Download>,
    /// The piece that is being written.
    writing: Option<Task<()>>,
    decoding_thumbnail: Option<Task<()>>,
    /// The open image's, by its copy: one that isn't open any more leaves
    /// the line for its turn.
    decoding_image: Option<(CopyName, Task<()>)>,
    thumbnails: HashMap<CopyName, Arc<RenderImage>>,
    image: Option<(CopyName, Arc<RenderImage>)>,
}

/// Where `target`'s download is, as the disk has it.
fn spot(target: &Target) -> Spot {
    Spot { session: target.store.as_str().into(), send: target.send.to_string(), name: target.name.as_str().into() }
}

/// What is at the original's path now. It is looked at as the file manager's
/// check does, so what couldn't be shown isn't taken for the original.
fn original_now(original: &Original) -> OriginalNow {
    let Some(path) = &original.path else { return OriginalNow::Elsewhere };
    match links::look_at(path) {
        Ok(found) => OriginalNow::of(original, found.len(), found.modified().ok().and_then(nanoseconds)),
        Err(OpenError::Gone(Gone::Missing)) => OriginalNow::Missing,
        Err(_) => OriginalNow::Other,
    }
}

/// `time` in nanoseconds since 1970, as the server writes a sent file's.
fn nanoseconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos()).ok().map(|before| -before),
    }
}

/// What a press says when there is nowhere to download to.
const NO_DIRECTORY: &str = "there is no directory for downloads";

/// A download at one of its pieces.
enum Piece {
    First { dir: Option<SessionsDir>, target: Target, from: From },
    /// One after it, with the download so far.
    Next(Option<Download>),
}

/// Writes `pieces`, the last ones when they `end` the download, which gives
/// it its name: the download to go on with, or its path.
fn write(piece: Piece, pieces: &Pieces, ends: bool) -> Result<(Option<Download>, Option<String>), String> {
    let written = || -> std::io::Result<(Option<Download>, Option<String>)> {
        let mut download = match piece {
            Piece::First { dir: Some(dir), target, from } => Download::begin(&dir, &spot(&target), from)?,
            Piece::First { dir: None, .. } => return Err(std::io::Error::other(NO_DIRECTORY)),
            Piece::Next(Some(download)) => download,
            // Never one that starts in the middle of the file.
            Piece::Next(None) => return Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        for data in &pieces.0 {
            download.write(data)?;
        }
        match ends {
            true => Ok((None, Some(download.finish()?))),
            false => Ok((Some(download), None)),
        }
    };
    written().map_err(|error| format!("it couldn't be downloaded: {error}"))
}

/// Removes the downloads of sessions that weren't used for `keep_days`, and
/// the oldest ones past the bound on all of them. For the background
/// executor. A second Brindle's sweep may run beside it.
pub fn sweep_downloads(dir: &SessionsDir, keep_days: u32, now: SystemTime) {
    let found = match downloads::list(dir) {
        Ok(found) => found,
        Err(error) => return log::warn!("not sweeping the downloads of sent files: {error}"),
    };
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let swept = names::sweep(&found, keep_days, now);
    let of = |name: &String| found.iter().find(|session| session.name == *name);
    let sessions = swept.sessions.iter().filter_map(|name| Some((of(name)?, None)));
    let sends = swept.sends.iter().filter_map(|(name, send)| Some((of(name)?, Some(send.as_str()))));
    for (session, send) in sessions.chain(sends) {
        log::info!("removing the downloads in {}/{}", session.name, send.unwrap_or("*"));
        for error in downloads::remove(dir, session, send) {
            log::warn!("a download stays for the next sweep: {error}");
        }
    }
}

impl Agent {
    /// Shows sent file `at` selected in its folder, and nothing else: the
    /// original while it is as it was sent, or a download of the server's
    /// copy. Its row says how that goes, and why it didn't; when the palette
    /// asked (`by`), the window's notice line says why too.
    pub fn show_sent(&mut self, at: SentAt, by: ShownBy, cx: &mut Context<Self>) {
        let place = self.sent_place();
        self.model.press_sent(at, &place, by);
        self.drive_sent(cx);
    }

    /// Does what the model wants done about sent files, and draws what that
    /// changed.
    pub(super) fn drive_sent(&mut self, cx: &mut Context<Self>) {
        let mut worked = false;
        let remote = !self.host.is_local();
        let makes_small = remote && self.requests().is_some_and(|requests| requests.offers_small_pictures());
        self.model.read_pictures_from(Server { remote, makes_small });
        while let Some(work) = self.model.sent_work() {
            worked = true;
            match work {
                SentWork::Look { at, original, target } => self.look_at_sent(at, original, target, cx),
                SentWork::Read { id, offset, purpose, within } => {
                    let asked = self.through(|requests| requests.read_sent(id.0, offset, purpose, within));
                    self.model.sent_asked(asked);
                }
                SentWork::Drop(request) => self.drop_read(request),
                SentWork::Write { at, target, remote, starts, ends, pieces } => {
                    let held = self.sent.download.take();
                    let step = match starts {
                        true => {
                            let from = if remote { From::Remote } else { From::Here };
                            Piece::First { dir: Settings::get(cx).sessions_dir().cloned(), target, from }
                        }
                        false => Piece::Next(held),
                    };
                    let written = cx.background_executor().spawn(async move { write(step, &pieces, ends) });
                    self.sent.writing = Some(cx.spawn(async move |this, cx| {
                        let written = written.await;
                        this.update(cx, |this, cx| {
                            let written = written.map(|(download, path)| {
                                this.sent.download = download;
                                path
                            });
                            if let Some((request, upto)) = this.model.sent_written(&at, written) {
                                this.read_taken(request, upto);
                            }
                            this.drive_sent(cx);
                        })
                        .ok();
                    }));
                }
                SentWork::Abandon => self.abandon_download(cx),
                SentWork::Show { at, path, download } => self.show_file(at, path, download, cx),
                SentWork::Thumbnail { shot, pieces } => {
                    let copy = shot.copy;
                    let turn = DecodeLine::of(cx).turn();
                    self.sent.decoding_thumbnail = Some(cx.spawn(async move |this, cx| {
                        let turn = turn.await;
                        let drawn = cx.background_executor().spawn(async move { pictures::draw(turn, pieces.0, shot.picture, THUMBNAIL_EDGE) }).await;
                        this.update(cx, |this, cx| this.thumbnail_drawn(copy, drawn, cx)).ok();
                    }));
                }
                SentWork::Image { shot, pieces } => {
                    let copy = shot.copy;
                    let turn = DecodeLine::of(cx).turn();
                    let decoding = cx.spawn({
                        let copy = copy.clone();
                        async move |this, cx| {
                            let turn = turn.await;
                            let drawn = cx.background_executor().spawn(async move { pictures::draw(turn, pieces.0, shot.picture, IMAGE_EDGE) }).await;
                            this.update(cx, |this, cx| this.image_drawn(copy, drawn, cx)).ok();
                        }
                    });
                    self.sent.decoding_image = Some((copy, decoding));
                }
                SentWork::Say(why) => cx.emit(AttachNotice(why)),
            }
        }
        // The pixels of an image that isn't open any more go with its view.
        let open = self.model.image().map(|image| &image.shot.copy);
        if self.sent.decoding_image.as_ref().is_some_and(|(copy, _)| Some(copy) != open) {
            self.sent.decoding_image = None;
        }
        if self.sent.image.as_ref().is_some_and(|(copy, _)| Some(copy) != open)
            && let Some((_, image)) = self.sent.image.take()
        {
            cx.drop_image(image, None);
        }
        if self.model.sent_rows_moved() {
            // What is waiting to be drawn goes first, so the blocks' places
            // are the scroller's.
            self.emit_splices(Due::All, cx);
            for (which, splice) in self.model.sent_splices() {
                match which {
                    Which::Main => self.splices(vec![splice], cx),
                    Which::Subagent => self.subagent_splices(vec![splice], cx),
                }
            }
        }
        if worked {
            cx.notify();
        }
    }

    /// Looks at the original of `at` and for a download that is there.
    fn look_at_sent(&mut self, at: SentAt, original: Option<Original>, target: Option<Target>, cx: &mut Context<Self>) {
        let dir = Settings::get(cx).sessions_dir().cloned();
        let looked = cx.background_executor().spawn(async move {
            let now = original.as_ref().map_or(OriginalNow::Elsewhere, original_now);
            let there = match (dir, target) {
                (Some(dir), Some(target)) => downloads::existing(&dir, &spot(&target)).map_err(|error| error.to_string()),
                (None, Some(_)) => Err(NO_DIRECTORY.to_string()),
                (Some(_) | None, None) => Ok(None),
            };
            (now, there)
        });
        cx.spawn(async move |this, cx| {
            let (now, there) = looked.await;
            this.update(cx, |this, cx| {
                let place = this.sent_place();
                this.model.sent_looked(&at, now, there, &place);
                this.drive_sent(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Asks the file manager to show `path` ([`links::show_in_folder`]),
    /// which looks at it first on a thread of its own.
    fn show_file(&mut self, at: SentAt, path: String, download: Option<Target>, cx: &mut Context<Self>) {
        let settings = Settings::get(cx);
        let (opener, dir) = (settings.folder_opener().clone(), settings.sessions_dir().cloned());
        let opened = links::show_in_folder(&path, &opener, cx);
        cx.spawn(async move |this, cx| {
            // An opener that went without a word has nothing to say.
            let shown = opened.await.unwrap_or(Ok(()));
            if let Err(error) = &shown {
                log::warn!("{}", links::show_failure_text(&path, error));
            }
            if let (Ok(()), Some(dir), Some(target)) = (&shown, dir, download) {
                let noted = move || downloads::note_shown(&dir, target.store.as_str());
                if let Err(error) = cx.background_executor().spawn(async move { noted() }).await {
                    log::warn!("a sweep may take the download at {path} for an old one: {error}");
                }
            }
            this.update(cx, |this, cx| {
                this.model.sent_shown(&at, shown.map_err(|error| links::reason(&error)));
                this.drive_sent(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Gives up the download that is being written: what there is of it is
    /// removed on the background executor.
    fn abandon_download(&mut self, cx: &mut Context<Self>) {
        self.sent.writing = None;
        if let Some(download) = self.sent.download.take() {
            cx.background_executor().spawn(async move { drop(download) }).detach();
        }
    }

    /// The zone is left: what is on its way for its sent files ends, and a
    /// half-written download is removed now, since the app may be quitting
    /// (`process R16`).
    pub(super) fn leave_sent(&mut self) {
        self.sent.writing = None;
        self.sent.download = None;
        self.sent.decoding_thumbnail = None;
        self.sent.decoding_image = None;
    }

    fn thumbnail_drawn(&mut self, copy: CopyName, drawn: Result<Arc<RenderImage>, pictures::Undrawable>, cx: &mut Context<Self>) {
        let image = drawn.inspect_err(|why| log::debug!("the thumbnail of sent file {} can't be drawn: {why:?}", copy.id)).ok();
        let (kept, gone) = self.model.thumbnail_decoded(&copy, image.is_some());
        for old in gone {
            if let Some(image) = self.sent.thumbnails.remove(&old) {
                cx.drop_image(image, None);
            }
        }
        if let (true, Some(image)) = (kept, image) {
            self.sent.thumbnails.insert(copy, image);
        }
        self.drive_sent(cx);
        cx.notify();
    }

    fn image_drawn(&mut self, copy: CopyName, drawn: Result<Arc<RenderImage>, pictures::Undrawable>, cx: &mut Context<Self>) {
        let image = drawn.inspect_err(|why| log::debug!("sent image {}: {UNDRAWABLE}: {why:?}", copy.id)).ok();
        self.model.image_decoded(&copy, image.is_some());
        // Closed, or another opened, meanwhile: `drive_sent` lets it go.
        self.sent.image = image.map(|image| (copy, image));
        self.drive_sent(cx);
        cx.notify();
    }
}

/// What the zone's view asks for the pictures (`agents-sent-files`, tasks 5.1
/// to 5.5).
impl Agent {
    /// The blocks `in_view` of list `which` are drawn: the thumbnails there,
    /// and near there, are read.
    pub fn pictures_in_view(&mut self, which: Which, in_view: std::ops::Range<usize>, looked: Looked, cx: &mut Context<Self>) {
        self.model.pictures_in_view(which, in_view, looked);
        self.drive_sent(cx);
    }

    /// The pixels of `copy`'s thumbnail, while the zone keeps them.
    pub fn thumbnail_pixels(&self, copy: &CopyName) -> Option<Arc<RenderImage>> {
        self.sent.thumbnails.get(copy).cloned()
    }

    /// The pixels of the open image, once it was decoded.
    pub fn image_pixels(&self) -> Option<Arc<RenderImage>> {
        self.sent.image.as_ref().map(|(_, image)| image.clone())
    }

    /// Opens the image view on picture `index` of entry `entry`.
    pub fn open_image(&mut self, entry: super::transcript::EntryId, index: usize, cx: &mut Context<Self>) {
        if self.model.open_image(entry, index) {
            self.drive_sent(cx);
            cx.notify();
        }
    }

    /// The image view's previous or next image.
    pub fn step_image(&mut self, direction: super::model::Direction, cx: &mut Context<Self>) {
        if self.model.step_image(direction) {
            self.drive_sent(cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use gpui::{BorrowAppContext as _, TestAppContext};

    use super::*;
    use crate::agent::model::Direction;
    use crate::agent::model::pictures::{ImageState, Thumbnail};
    use crate::agent::model::sent::{Place, SentRow};
    use crate::agent::test_support::{Call, Zone, added, app, ready, settle, user};
    use crate::agent::transcript::{
        Entry, EntryId, Event, ImageType, Picture, SentCopy, SentFile, SentFiles, SentId, SentPath, SentState, StoreName,
    };
    use crate::config::RemoteTarget;
    use crate::server::Host;
    use crate::server::agent::{AttachmentChunk, ReplyError};
    use crate::settings::FolderOpener;
    use crate::test_support::TempDir;
    use crate::agent::model::Shown;

    const STORE: &str = "20261223-0123456789abcdef";

    /// A sent file whose original is at `path`, with copy `id` kept.
    fn kept(path: &Path, id: u64, picture: Option<(u32, u32)>) -> SentFile {
        let picture = picture.and_then(|(width, height)| Picture::new(ImageType::Png, width, height));
        let original = Original { path: Some(path.display().to_string()), bytes: 4, modified: Some(1) };
        let copy = SentCopy::Kept { store: StoreName::new(STORE).expect("a name"), id: SentId(id), picture };
        SentFile::new(SentPath::new(&path.display().to_string()), SentState::There { original, copy })
    }

    /// A zone whose agent sent `files` as entry 2, and whose downloads go to
    /// `sessions` in `dir`. The file manager is a program that isn't there,
    /// until a test names one that is.
    fn zone_with(dir: &TempDir, files: Vec<SentFile>, cx: &mut TestAppContext) -> Zone {
        let sessions = downloads::dir_named(Some(dir.join("sessions").into()), None).expect("a directory");
        let nothing = FolderOpener::Program(dir.join("no-such-program").display().to_string());
        cx.update(|cx| {
            cx.update_global::<Settings, _>(|settings, _| *settings = std::mem::replace(settings, bare()).with_folder_opener(nothing).with_sessions_dir(Some(sessions)));
        });
        let mut zone = Zone::new(None, cx);
        zone.feed(&[ready(), added(1, user("go")), Event::Added { id: EntryId(2), entry: Entry::Sent { caption: None, files: SentFiles::Looked { files } } }]);
        settle(cx);
        zone.take_calls();
        zone
    }

    fn bare() -> Settings {
        Settings::new(Default::default(), Default::default(), Vec::new(), Settings::unused_config_path())
    }

    fn press(zone: &Zone, path: &Path, index: usize, cx: &mut TestAppContext) {
        let at = SentAt { shown: Shown::Main, entry: EntryId(2), index, path: path.display().to_string() };
        zone.agent.update(cx, |agent, cx| agent.show_sent(at, ShownBy::Row, cx));
        settle(cx);
    }

    /// The server's answer to the zone's last read.
    fn answer(zone: &mut Zone, offset: u64, total: u64, data: &[u8], cx: &TestAppContext) {
        let request = zone.last_request();
        zone.sink.attachment(request, AttachmentChunk { id: 1, offset, total, data: data.to_vec() });
        settle(cx);
    }

    /// The row of file `index`.
    fn row(zone: &Zone, index: usize, cx: &TestAppContext) -> SentRow {
        zone.agent.read_with(cx, |agent, _| {
            let block = agent.model().blocks_of(Which::Main).iter().find(|block| block.entry == EntryId(2)).expect("the send's block");
            let crate::agent::model::BlockBody::Sent { files, .. } = &block.body else { panic!("not a send") };
            agent.model().sent_rows(Which::Main, EntryId(2), files, &Place::Here).remove(index)
        })
    }

    /// What the row of file `index` says under its name.
    fn under(zone: &Zone, index: usize, cx: &TestAppContext) -> Option<String> {
        row(zone, index, cx).under
    }

    fn send_folder(dir: &TempDir) -> PathBuf {
        dir.join("sessions").join(STORE).join("1")
    }

    fn names(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let mut names: Vec<String> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// The spec's "The original changed" and "Pressed again": the bytes that
    /// were sent are shown, under the file's name, and fetched once.
    #[cfg(unix)]
    #[test]
    fn a_changed_original_is_downloaded_and_shown_and_fetched_once() {
        use std::time::Duration;

        let mut cx = app();
        let dir = TempDir::new("sent-download");
        let original = dir.join("build.log");
        std::fs::write(&original, "changed since").unwrap();
        let mut zone = zone_with(&dir, vec![kept(&original, 1, None)], &mut cx);
        let (opener, log) = (dir.join("opener"), dir.join("opened"));
        crate::test_support::write_executable(&opener, &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\n", log.display()));
        cx.update(|cx| cx.update_global::<Settings, _>(|settings, _| settings.set_folder_opener(FolderOpener::Program(opener.display().to_string()))));
        // Until the press is over, which its row's tooltip then says, and not
        // only the program it ran: a second press before that is nothing.
        let shown = |zone: &Zone, lines: usize, cx: &TestAppContext| {
            crate::test_support::wait::until("the folder opener ran", Duration::from_secs(10), || {
                settle(cx);
                let over = row(zone, 0, cx).tip != original.display().to_string();
                std::fs::read_to_string(&log).ok().filter(|log| over && log.lines().count() == lines)
            })
        };

        press(&zone, &original, 0, &mut cx);
        assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)]);
        answer(&mut zone, 0, 4, b"se", &cx);
        assert_eq!(zone.take_calls(), [Call::ReadTaken(1, 2)], "written, so more may come");
        assert!(names(&send_folder(&dir)).iter().all(|name| name.ends_with(".part")), "nothing has its name yet");
        answer(&mut zone, 2, 4, b"nt", &cx);
        let first = shown(&zone, 1, &cx);
        let download = std::fs::canonicalize(send_folder(&dir)).unwrap().join("build.log");
        assert_eq!(first.trim_end(), download.display().to_string());
        assert_eq!(std::fs::read(&download).unwrap(), b"sent");
        assert_eq!(names(&send_folder(&dir)), ["build.log"]);

        press(&zone, &original, 0, &mut cx);
        shown(&zone, 2, &cx);
        assert_eq!(zone.take_calls(), [], "it is there");
    }

    /// The spec's "The connection is lost", and a zone that closes: nothing is
    /// left of the download, under any name.
    #[test]
    fn a_download_that_ends_early_leaves_nothing() {
        for ends in ["lost", "closed", "quit", "dropped"] {
            let mut cx = app();
            let dir = TempDir::new("sent-broken");
            let gone = dir.join("gone.txt");
            let mut zone = zone_with(&dir, vec![kept(&gone, 1, None)], &mut cx);
            press(&zone, &gone, 0, &mut cx);
            answer(&mut zone, 0, 4, b"se", &cx);
            assert_eq!(names(&send_folder(&dir)).len(), 1, "{ends}: a part");
            match ends {
                "lost" => {
                    let request = zone.last_request();
                    zone.sink.reply(request, Err(ReplyError::Unanswered("the connection was lost".into())));
                    settle(&cx);
                    assert_eq!(under(&zone, 0, &cx).as_deref(), Some("the connection was lost"));
                }
                "closed" => zone.agent.update(&mut cx, |agent, _| agent.close()),
                "quit" => zone.agent.update(&mut cx, |agent, _| agent.quit_with(None)),
                _ => {
                    drop(zone);
                    cx.update(|_| {});
                }
            }
            settle(&cx);
            assert_eq!(names(&send_folder(&dir)), [""; 0], "{ends}");
        }
    }

    /// The spec's "Pressed again" after a failure: the reason shows on the
    /// row, and a new press starts the read over from its first byte.
    #[test]
    fn a_press_after_a_failed_download_tries_again() {
        let mut cx = app();
        let dir = TempDir::new("sent-retry");
        let gone = dir.join("gone.txt");
        let mut zone = zone_with(&dir, vec![kept(&gone, 1, None)], &mut cx);
        press(&zone, &gone, 0, &mut cx);
        assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)]);
        answer(&mut zone, 0, 4, b"se", &cx);
        assert_eq!(zone.take_calls(), [Call::ReadTaken(1, 2)]);
        let request = zone.last_request();
        zone.sink.reply(request, Err(ReplyError::Unanswered("the connection was lost".into())));
        settle(&cx);
        assert_eq!(under(&zone, 0, &cx).as_deref(), Some("the connection was lost"));
        assert_eq!(names(&send_folder(&dir)), [""; 0], "nothing is left of the first try");
        press(&zone, &gone, 0, &mut cx);
        assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)], "from the first byte");
    }

    /// With no home directory, or one that can't be used, the row says so and
    /// nothing is fetched.
    #[test]
    fn a_download_with_nowhere_to_go_says_so() {
        let mut cx = app();
        let dir = TempDir::new("sent-nowhere-to-go");
        let gone = dir.join("gone.txt");
        let zone = zone_with(&dir, vec![kept(&gone, 1, None)], &mut cx);
        std::fs::write(dir.join("sessions"), "a file").unwrap();
        press(&zone, &gone, 0, &mut cx);
        assert!(under(&zone, 0, &cx).is_some_and(|why| why.ends_with("isn't a folder")), "{:?}", under(&zone, 0, &cx));
        cx.update(|cx| cx.update_global::<Settings, _>(|settings, _| *settings = bare()));
        press(&zone, &gone, 0, &mut cx);
        assert_eq!(under(&zone, 0, &cx).as_deref(), Some(NO_DIRECTORY));
        assert_eq!(zone.take_calls(), []);
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut image = brindle_pictures::RgbaImage::new(width, height);
        image.pixels_mut().for_each(|pixel| pixel.0 = [1, 2, 3, 255]);
        brindle_pictures::png(&image).unwrap()
    }

    /// A thumbnail is read and decoded, one that is damaged is an icon and
    /// the zone goes on, and the open image goes with its view.
    #[test]
    fn pictures_are_decoded_and_let_go() {
        let mut cx = app();
        let dir = TempDir::new("sent-pictures");
        let files = [1, 2].map(|id| kept(&dir.join(format!("{id}.png")), id, Some((600, 300))));
        let copies = [1, 2].map(|id| CopyName { store: StoreName::new(STORE).unwrap(), id: SentId(id) });
        let mut zone = zone_with(&dir, files.to_vec(), &mut cx);
        let blocks = zone.agent.read_with(&cx, |agent, _| agent.model().blocks_of(Which::Main).len());
        zone.agent.update(&mut cx, |agent, cx| agent.pictures_in_view(Which::Main, 0..blocks, Looked::Moved, cx));
        assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)]);
        let bytes = png(600, 300);
        answer(&mut zone, 0, bytes.len() as u64, &bytes, &cx);
        let size = |zone: &Zone, cx: &TestAppContext| zone.agent.read_with(cx, |agent, _| agent.thumbnail_pixels(&copies[0]).map(|image| image.size(0).width.0));
        assert_eq!(size(&zone, &cx), Some(264));
        assert_eq!(zone.take_calls(), [Call::ReadSent(2, 0)]);
        answer(&mut zone, 0, 100, &bytes[..100], &cx);
        zone.agent.read_with(&cx, |agent, _| {
            assert_eq!(agent.model().thumbnail(&copies[1]), Thumbnail::Failed);
            assert!(agent.thumbnail_pixels(&copies[1]).is_none());
        });

        zone.agent.update(&mut cx, |agent, cx| agent.open_image(EntryId(2), 0, cx));
        assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)]);
        answer(&mut zone, 0, bytes.len() as u64, &bytes, &cx);
        zone.agent.read_with(&cx, |agent, _| {
            assert_eq!(agent.model().image().map(|image| image.state.clone()), Some(ImageState::Shown));
            assert_eq!(agent.image_pixels().map(|image| image.size(0).width.0), Some(600), "at its own size");
        });
        zone.agent.update(&mut cx, |agent, cx| agent.step_image(Direction::Next, cx));
        zone.agent.read_with(&cx, |agent, _| assert!(agent.image_pixels().is_none(), "only the open one is held"));
        answer(&mut zone, 0, 100, &bytes[..100], &cx);
        zone.agent.read_with(&cx, |agent, _| assert!(matches!(agent.model().image().map(|image| &image.state), Some(ImageState::Failed(_)))));
        zone.agent.update(&mut cx, |agent, cx| agent.close_sheet(cx));
        zone.agent.read_with(&cx, |agent, _| assert!(agent.model().image().is_none() && agent.image_pixels().is_none()));
        assert_eq!(size(&zone, &cx), Some(264), "the thumbnail stays");
    }

    /// `agents-small-thumbnails`: on a remote a large image's thumbnail comes
    /// from the server's small picture, which is pixel for pixel the one that
    /// Brindle makes of the image on this machine, and opening it reads the
    /// image. One of another size is never drawn.
    #[test]
    fn a_remotes_thumbnail_comes_small_and_looks_the_same() {
        let mut image = brindle_pictures::RgbaImage::new(600, 300);
        image.enumerate_pixels_mut().for_each(|(x, y, pixel)| pixel.0 = [(x / 3) as u8, y as u8, (x + y) as u8, (y / 2 + 100) as u8]);
        let whole = brindle_pictures::png(&image).unwrap();
        let header = brindle_pictures::Header { kind: brindle_pictures::Kind::Png, width: 600, height: 300 };
        let made = |edge| brindle_pictures::png(&brindle_pictures::draw(&whole, header, edge).unwrap()).unwrap();
        let copy = |id| CopyName { store: StoreName::new(STORE).unwrap(), id: SentId(id) };
        let mut seen = Vec::new();
        for host in [Host::Local, Host::named("A8", RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() })] {
            let mut cx = app();
            let dir = TempDir::new("sent-small");
            let files = [1, 2].map(|id| {
                let mut file = kept(&dir.join(format!("{id}.png")), id, Some((600, 300)));
                let SentState::There { original, .. } = &mut file.state else { panic!("{file:?}") };
                original.bytes = 3_000_000;
                file
            });
            let mut zone = zone_with(&dir, files.to_vec(), &mut cx);
            let remote = !host.is_local();
            zone.agent.update(&mut cx, |agent, _| agent.host = host);
            let blocks = zone.agent.read_with(&cx, |agent, _| agent.model().blocks_of(Which::Main).len());
            zone.agent.update(&mut cx, |agent, cx| agent.pictures_in_view(Which::Main, 0..blocks, Looked::Moved, cx));
            let bytes = if remote { made(THUMBNAIL_EDGE) } else { whole.clone() };
            assert_eq!(zone.take_calls(), [if remote { Call::ReadSmall(1, 0, THUMBNAIL_EDGE) } else { Call::ReadSent(1, 0) }]);
            answer(&mut zone, 0, bytes.len() as u64, &bytes, &cx);
            zone.agent.read_with(&cx, |agent, _| {
                let drawn = agent.thumbnail_pixels(&copy(1)).expect("it shows");
                assert_eq!(drawn.size(0).width.0, 264);
                seen.push(drawn.as_bytes(0).unwrap().to_vec());
            });
            if remote {
                assert_eq!(zone.take_calls(), [Call::ReadSmall(2, 0, THUMBNAIL_EDGE)]);
                let wrong = made(100);
                answer(&mut zone, 0, wrong.len() as u64, &wrong, &cx);
                zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().thumbnail(&copy(2)), Thumbnail::Failed));
                assert_eq!(zone.take_calls(), [], "nor is the image read for it");
                zone.agent.update(&mut cx, |agent, cx| agent.open_image(EntryId(2), 0, cx));
                assert_eq!(zone.take_calls(), [Call::ReadSent(1, 0)]);
            }
        }
        assert!(seen[0] == seen[1], "another picture");
    }

    /// Stepping on while another zone's picture is decoded: the images that
    /// aren't open any more leave the line, with their bytes, and what waits
    /// holds no thread (the test's one thread would never come back).
    #[test]
    fn an_image_stepped_past_leaves_the_line() {
        let mut cx = app();
        let dir = TempDir::new("sent-line");
        let files = [1, 2, 3].map(|id| kept(&dir.join(format!("{id}.png")), id, Some((600, 300))));
        let mut zone = zone_with(&dir, files.to_vec(), &mut cx);
        let another = futures::executor::block_on(cx.update(DecodeLine::of).turn());
        let bytes = png(600, 300);
        zone.agent.update(&mut cx, |agent, cx| agent.open_image(EntryId(2), 0, cx));
        for step in 0..3 {
            answer(&mut zone, 0, bytes.len() as u64, &bytes, &cx);
            zone.agent.read_with(&cx, |agent, _| {
                assert_eq!(agent.model().image().map(|image| image.state.clone()), Some(ImageState::Decoding), "{step}");
                assert_eq!(agent.sent.decoding_image.as_ref().map(|(copy, _)| copy.id), Some(SentId(step + 1)));
            });
            if step < 2 {
                zone.agent.update(&mut cx, |agent, cx| agent.step_image(Direction::Next, cx));
                zone.agent.read_with(&cx, |agent, _| assert!(agent.sent.decoding_image.is_none(), "it left the line"));
            }
        }
        drop(another);
        settle(&cx);
        zone.agent.read_with(&cx, |agent, _| assert_eq!(agent.model().image().map(|image| image.state.clone()), Some(ImageState::Shown)));
    }

    fn write_download(dir: &SessionsDir, session: &str, send: &str, name: &str) -> PathBuf {
        let spot = Spot { session: session.into(), send: send.into(), name: name.into() };
        let mut download = Download::begin(dir, &spot, From::Here).unwrap();
        download.write(b"x").unwrap();
        PathBuf::from(download.finish().unwrap())
    }

    /// The spec's "Old downloads", "Keeping nothing", and "Removed while a
    /// zone is open": what the pure plan names is what goes, and nothing
    /// else in the directory.
    #[test]
    fn a_sweep_removes_old_sessions_and_leaves_the_rest() {
        use std::time::Duration;

        let temp = TempDir::new("sent-sweep");
        let dir = downloads::dir_named(Some(temp.join("sessions").into()), None).unwrap();
        sweep_downloads(&dir, 14, SystemTime::now());
        assert!(!temp.join("sessions").exists(), "a sweep makes nothing");
        let other = "20261201-0123456789abcdef";
        let old = write_download(&dir, STORE, "1", "old.txt");
        let shown = write_download(&dir, other, "1", "shown.txt");
        let mine = temp.join("sessions").join("mine");
        std::fs::create_dir(&mine).unwrap();
        std::fs::write(mine.join("a.txt"), "x").unwrap();
        let hour = Duration::from_secs(3600);
        sweep_downloads(&dir, 0, SystemTime::now() + hour);
        assert!(old.exists() && shown.exists(), "an hour old, keeping nothing");
        // Fifteen days on, one of them was shown the day before.
        let later = SystemTime::now() + 15 * 24 * hour;
        let marker = shown.parent().unwrap().with_file_name("brindle-downloads");
        std::fs::OpenOptions::new().append(true).open(marker).unwrap().set_modified(later - 24 * hour).unwrap();
        sweep_downloads(&dir, 14, later);
        assert!(!old.exists() && shown.exists());
        assert_eq!(names(&temp.join("sessions")), [other, "mine"]);
        sweep_downloads(&dir, 14, later + 14 * 24 * hour);
        assert_eq!(names(&temp.join("sessions")), ["mine"]);
        assert_eq!(names(&mine), ["a.txt"]);
        assert!(write_download(&dir, other, "1", "shown.txt").exists(), "made again by the next press");
    }

    /// The bound on all downloads together, with files that hold nothing but
    /// their length (which Windows would take on the disk): the oldest send
    /// goes, and one of the last hour doesn't.
    #[cfg(unix)]
    #[test]
    fn a_sweep_keeps_downloads_to_their_bound() {
        use std::time::Duration;

        let temp = TempDir::new("sent-sweep-bound");
        let dir = downloads::dir_named(Some(temp.join("sessions").into()), None).unwrap();
        let now = SystemTime::now();
        let large = |send: &str, hours: u64| {
            let path = write_download(&dir, STORE, send, "large.bin");
            let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_len(names::TOTAL / 2 + 1).unwrap();
            file.set_modified(now - Duration::from_secs(hours * 3600)).unwrap();
            path
        };
        let (older, oldest, newest) = (large("1", 30), large("2", 40), large("3", 0));
        sweep_downloads(&dir, 14, now);
        assert!(!oldest.exists() && !older.exists() && newest.exists());
        let running = large("4", 0);
        sweep_downloads(&dir, 14, now);
        assert!(newest.exists() && running.exists(), "both of the last hour");
    }
}
