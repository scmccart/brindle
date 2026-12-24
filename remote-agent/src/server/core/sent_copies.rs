//! The copies of the files agents sent, written, removed, and listed
//! (OpenSpec change `agents-sent-files`, design decisions 2 and 3). All of
//! it is file work that the system may hold up, so none of it is on the
//! core's loop:
//!
//! - **A look's thread copies** ([`Copier`]) from the handle its file was
//!   found by, a piece at a time into `<number>.part` in the session's
//!   store, which gets its name once it is whole. What was looked at is what
//!   is copied, whatever has its path by then. The file is the agent's: it
//!   may grow, shrink, or fail while it is read, so at most the length that
//!   was seen is taken.
//! - **One thread does the rest** ([`Chores`]), in the order it is given:
//!   it lists an adopted session's store, removes the copies that no entry
//!   names any more, and removes the store of a session that is over. It is
//!   never joined, and an exit waits for it a moment at most.
//!
//! What goes, and when there is room, is the pure [`copies`](super::copies)'
//! to say. The directory is made private as the attachment store's is, and
//! nothing in it is named by the file.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use brindle_transcript::{MAX_SENT_BYTES, NotKept, PICTURE_HEAD, SentId, StoreName};

use super::copies::{Need, Room};
use super::{attachments, log};
use crate::server::platform::store;

/// How much is copied between two looks at the time.
const PIECE: usize = 1024 * 1024;

/// A session's store of sent files, as the threads are told of it.
#[derive(Debug, Clone)]
pub(super) struct Place {
    pub(super) store: StoreName,
    /// The attachments directory it is in.
    pub(super) root: PathBuf,
    pub(super) dir: PathBuf,
    /// What its marker says ([`attachments::owned_marker`]).
    pub(super) marker: String,
}

impl Place {
    fn file(&self, id: SentId) -> PathBuf {
        self.dir.join(id.to_string())
    }

    fn part(&self, id: SentId) -> PathBuf {
        self.dir.join(format!("{id}.part"))
    }

    /// Makes both directories, the user's alone, and marks the store as this
    /// core's, to go with its session.
    fn make(&self) -> io::Result<()> {
        store::make_private(&self.root)?;
        store::make_private(&self.dir)?;
        match store::write_new(&self.dir.join(attachments::MARKER), self.marker.as_bytes()) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => {
                // One that was made and not written, on a full disk, would be
                // taken for a whole one, and the store for another core's.
                store::remove(&self.dir.join(attachments::MARKER)).ok();
                Err(error)
            }
            Ok(()) => Ok(()),
        }
    }
}

/// What copies one look's files, on its thread.
pub(super) struct Copier<'a> {
    /// None when the session has no place for them.
    pub(super) place: Option<Place>,
    pub(super) room: Room,
    /// Whether the time is up, or nobody wants the files any more.
    pub(super) over: &'a dyn Fn() -> bool,
    /// Told of each copy that went to make room.
    pub(super) gone: &'a dyn Fn(SentId),
    /// Called once a copy has its first piece.
    pub(super) begun: &'a dyn Fn(),
}

impl Copier<'_> {
    /// Copies `from`, of `bytes` when it was looked at, whose first bytes
    /// `head` are read already, as copy `id`: how long the copy is.
    pub(super) fn copy(&mut self, from: &mut fs::File, head: &[u8], bytes: u64, id: SentId) -> Result<u64, NotKept> {
        if bytes > MAX_SENT_BYTES {
            return Err(NotKept::TooLarge);
        }
        if (self.over)() {
            return Err(NotKept::TooSlow);
        }
        let place = self.place.as_ref().ok_or(NotKept::Failed)?;
        place.make().map_err(|error| failed("its directory", &error))?;
        loop {
            match self.room.need(bytes) {
                Need::Fits => break,
                Need::NoRoom => return Err(NotKept::NoRoom),
                Need::Remove(older) => {
                    let removed = store::remove(&place.file(older));
                    if let Err(error) = &removed {
                        failed("an older one, to make room", error);
                    }
                    self.room.removed(removed.is_ok());
                    if removed.is_ok() {
                        (self.gone)(older);
                    }
                }
            }
        }
        let part = place.part(id);
        let written = self.write(from, head, bytes, &part).and_then(|(out, written)| {
            store::finish_copy(out, &part, &place.file(id)).map_err(|error| failed("its name", &error))?;
            Ok(written)
        });
        match written {
            Ok(written) => self.room.take(written),
            Err(_) => {
                if let Err(error) = store::remove(&part) {
                    failed("what was written of it", &error);
                }
            }
        }
        written
    }

    fn write(&self, from: &mut fs::File, head: &[u8], bytes: u64, part: &Path) -> Result<(fs::File, u64), NotKept> {
        let mut out = store::begin_copy(part).map_err(|error| failed("its file", &error))?;
        let put = |out: &mut fs::File, piece: &[u8]| out.write_all(piece).map_err(|error| failed("its bytes", &error));
        put(&mut out, head)?;
        (self.begun)();
        let mut written = head.len() as u64;
        let mut piece = Vec::new();
        while written < bytes {
            if (self.over)() {
                return Err(NotKept::TooSlow);
            }
            piece.clear();
            let most = (bytes - written).min(PIECE as u64);
            Read::by_ref(from).take(most).read_to_end(&mut piece).map_err(|error| failed("the file's own bytes", &error))?;
            // It is shorter than it was.
            if piece.is_empty() {
                break;
            }
            put(&mut out, &piece)?;
            written += piece.len() as u64;
        }
        // A copy that is done too late is one nobody hears of.
        if (self.over)() {
            return Err(NotKept::TooSlow);
        }
        Ok((out, written))
    }
}

/// A copy failed at `what`. The log gets the system's reason, and never a
/// path or a name, which are the agent's.
fn failed(what: &str, error: &io::Error) -> NotKept {
    log!("a file an agent sent isn't kept: {what} failed: {}", error.kind());
    NotKept::Failed
}

/// The first bytes of `file`, `bytes` long, for what they say it is: as many
/// as [`PICTURE_HEAD`], or all of it.
pub(super) fn head(file: &mut fs::File, bytes: u64) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    file.take(bytes.min(PICTURE_HEAD as u64)).read_to_end(&mut head)?;
    Ok(head)
}

/// Something for the one thread that tidies up.
#[derive(Debug)]
pub(super) enum Chore {
    /// List an adopted session's store, removing what no entry names: a
    /// copy whose entry was never kept, and what was half written.
    List { place: Place, named: BTreeSet<SentId> },
    Remove { place: Place, ids: Vec<SentId> },
    /// Remove a store whose session is over, `store` when it was one of this
    /// core's.
    End { store: Option<StoreName>, dir: PathBuf },
}

/// What became of one.
#[derive(Debug)]
pub(super) enum Tidied {
    /// What the store still keeps.
    Listed { store: StoreName, files: Vec<(SentId, u64)> },
    /// This copy is gone.
    Gone { store: StoreName, id: SentId },
    /// The store is, or couldn't be removed.
    Ended { store: StoreName },
    /// The chore is done.
    Done,
}

/// The thread that tidies up, started with the first chore.
#[derive(Default)]
pub(super) struct Chores {
    given: Option<Sender<Chore>>,
    /// How many aren't done.
    left: usize,
}

impl Chores {
    /// Gives it `chore`; `say` tells the core what becomes of each. One that
    /// can't be given is done by the next core's first sweep, or adoption.
    pub(super) fn give(&mut self, chore: Chore, say: impl Fn(Tidied) + Send + 'static) {
        if self.given.is_none() {
            let (sender, chores) = mpsc::channel();
            let started = std::thread::Builder::new().name("sent-chores".into()).spawn(move || tidy(&chores, &say));
            match started {
                Ok(_) => self.given = Some(sender),
                Err(error) => return log!("can't tidy up what agents sent: {error}"),
            }
        }
        if self.given.as_ref().is_some_and(|given| given.send(chore).is_ok()) {
            self.left += 1;
        }
    }

    pub(super) fn done(&mut self) {
        self.left = self.left.saturating_sub(1);
    }

    pub(super) fn is_done(&self) -> bool {
        self.left == 0
    }
}

fn tidy(chores: &Receiver<Chore>, say: &dyn Fn(Tidied)) {
    while let Ok(chore) = chores.recv() {
        if catch_unwind(AssertUnwindSafe(|| do_chore(chore, say))).is_err() {
            log!("tidying up what an agent sent failed");
        }
        say(Tidied::Done);
    }
}

fn do_chore(chore: Chore, say: &dyn Fn(Tidied)) {
    match chore {
        Chore::List { place, named } => {
            let files = list(&place, &named).unwrap_or_else(|error| {
                failed("a list of the copies", &error);
                Vec::new()
            });
            say(Tidied::Listed { store: place.store, files });
        }
        Chore::Remove { place, ids } => {
            for id in ids {
                match store::remove(&place.file(id)) {
                    Ok(()) => say(Tidied::Gone { store: place.store.clone(), id }),
                    Err(error) => {
                        failed("its removal", &error);
                    }
                }
            }
        }
        Chore::End { store, dir } => {
            if let Err(error) = store::remove_dir(&dir) {
                log!("can't remove the sent files {}: {error}", dir.display());
            }
            if let Some(store) = store {
                say(Tidied::Ended { store });
            }
        }
    }
}

/// The copies in `place` that `named` has, the others and what was half
/// written removed.
fn list(place: &Place, named: &BTreeSet<SentId>) -> io::Result<Vec<(SentId, u64)>> {
    let mut kept = Vec::new();
    for listed in store::list(&place.dir)?.into_iter().filter(|listed| !listed.dir) {
        let copy = attachments::file_id(&listed.name);
        let half = listed.name.strip_suffix(".part").and_then(attachments::file_id);
        match (copy, half) {
            (Some(id), _) if named.contains(&SentId(id.0)) => kept.push((SentId(id.0), listed.bytes)),
            (None, None) => {}
            (Some(_), _) | (None, Some(_)) => {
                if let Err(error) = store::remove(&place.dir.join(&listed.name)) {
                    failed("its removal", &error);
                }
            }
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io::{Seek, SeekFrom};

    use super::*;
    use crate::server::core::copies::{Copies, Sent};
    use crate::server::dir::tests::TempDir;

    fn place(temp: &TempDir) -> Place {
        let store = StoreName::new("20261223-00ab34cd56ef7890").unwrap();
        let root = temp.0.join("attachments");
        let dir = root.join(store.as_str());
        Place { store, root, dir, marker: attachments::owned_marker("me") }
    }

    /// The names in `dir`, but for its marker.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = store::list(dir).unwrap().into_iter().map(|listed| listed.name).collect();
        names.retain(|name| name != attachments::MARKER);
        names.sort();
        names
    }

    /// A file of `bytes`, open and looked at, its path taken by another
    /// since.
    fn sent(temp: &TempDir, bytes: &[u8]) -> (fs::File, PathBuf) {
        let path = temp.0.join("sent");
        fs::write(&path, bytes).unwrap();
        (fs::OpenOptions::new().read(true).open(&path).unwrap(), path)
    }

    /// The room of a new session, holding `kept` copies of `size` each.
    fn room_with(place: &Place, kept: u64, size: u64) -> Room {
        let mut copies = Copies::default();
        copies.fresh(place.store.clone());
        copies.begin(&place.store, SentId(1), 1, Sent::Now);
        (1..=kept).for_each(|id| copies.kept(&place.store, SentId(id), size));
        copies.done(&place.store);
        copies.begin(&place.store, SentId(kept + 1), 1, Sent::Now)
    }

    /// One copy of `from` as `id`, whose time is up when `over` says so, and
    /// what `begun` does once its first piece is written.
    fn copy(
        place: &Place,
        room: Room,
        from: &mut fs::File,
        id: u64,
        over: &dyn Fn() -> bool,
        begun: &dyn Fn(),
    ) -> (Result<u64, NotKept>, Vec<u64>) {
        let gone = RefCell::new(Vec::new());
        let bytes = from.metadata().unwrap().len();
        let head = head(from, bytes).unwrap();
        let mut copier = Copier {
            place: Some(place.clone()),
            room,
            over,
            gone: &|id: SentId| gone.borrow_mut().push(id.0),
            begun,
        };
        let copied = copier.copy(from, &head, bytes, SentId(id));
        (copied, gone.into_inner())
    }

    const NEVER: &dyn Fn() -> bool = &|| false;
    const NOTHING: &dyn Fn() = &|| {};

    /// Bytes that differ from piece to piece.
    fn noise(len: usize) -> Vec<u8> {
        (0..len).map(|n| (n / 7 + n / 4_099) as u8).collect()
    }

    #[test]
    fn a_copy_is_what_was_looked_at() {
        let temp = TempDir::new("sent-copy");
        let place = place(&temp);
        for (id, len) in [(1, 0), (2, 5), (3, PIECE), (4, PIECE + 1), (5, 3 * PIECE + 7)] {
            let bytes = noise(len);
            let (mut from, path) = sent(&temp, &bytes);
            // Another file has its path by the time it is copied.
            fs::remove_file(&path).unwrap();
            fs::write(&path, "another").unwrap();
            let (copied, _) = copy(&place, room_with(&place, 0, 0), &mut from, id, NEVER, NOTHING);
            assert_eq!(copied, Ok(len as u64));
            assert!(store::read(&place.file(SentId(id)), u64::MAX).unwrap() == bytes, "{len}");
        }
        assert_eq!(names(&place.dir), ["1", "2", "3", "4", "5"]);
        let marker = store::read(&place.dir.join(attachments::MARKER), 64).unwrap();
        assert_eq!(marker, attachments::owned_marker("me").as_bytes());
    }

    /// The spec's "A file that grows while it is copied", and one that
    /// shrinks: at most the length that was seen, and what is there of it.
    #[test]
    fn a_file_that_changes_while_it_is_copied_keeps_its_bound() {
        let temp = TempDir::new("sent-changes");
        let place = place(&temp);
        let bytes = noise(2 * PIECE);
        let (mut from, path) = sent(&temp, &bytes);
        let grow = || {
            let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(&noise(5 * PIECE)).unwrap();
        };
        assert_eq!(copy(&place, room_with(&place, 0, 0), &mut from, 1, NEVER, &grow).0, Ok(bytes.len() as u64));
        assert!(store::read(&place.file(SentId(1)), u64::MAX).unwrap() == bytes);

        let (mut from, path) = sent(&temp, &bytes);
        let shrink = || fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(PIECE as u64 + 9).unwrap();
        assert_eq!(copy(&place, room_with(&place, 0, 0), &mut from, 2, NEVER, &shrink).0, Ok(PIECE as u64 + 9));
        assert!(store::read(&place.file(SentId(2)), u64::MAX).unwrap() == bytes[..PIECE + 9]);
    }

    /// Of a file over the limit nothing is written, however little of it is
    /// on the disk.
    #[test]
    fn a_huge_sparse_file_is_too_large() {
        let temp = TempDir::new("sent-sparse");
        let place = place(&temp);
        let (mut from, path) = sent(&temp, b"");
        // As small as shows it: Windows takes the room for all of it.
        fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_SENT_BYTES + 1).unwrap();
        assert_eq!(copy(&place, room_with(&place, 0, 0), &mut from, 1, NEVER, NOTHING).0, Err(NotKept::TooLarge));
        assert!(!place.dir.exists());
        // No more than its first bytes are read, whatever length is asked for.
        from.seek(SeekFrom::Start(0)).unwrap();
        assert_eq!(head(&mut from, 1 << 40).unwrap().len(), PICTURE_HEAD);
    }

    /// Out of time, or its session over, between two pieces and at the end:
    /// nothing is left of it.
    #[test]
    fn a_copy_that_is_stopped_leaves_nothing() {
        let temp = TempDir::new("sent-stopped");
        let place = place(&temp);
        for after in 0..4 {
            let (mut from, _) = sent(&temp, &noise(3 * PIECE));
            let asked = Cell::new(0);
            let over = || asked.replace(asked.get() + 1) >= after;
            let (copied, _) = copy(&place, room_with(&place, 0, 0), &mut from, 1, &over, NOTHING);
            assert_eq!(copied, Err(NotKept::TooSlow), "{after}");
            assert!(!place.dir.exists() || names(&place.dir).is_empty(), "{after}");
        }
    }

    /// The spec's "Making room", on the disk.
    #[test]
    fn older_copies_go_for_a_new_one_before_it_is_written() {
        let temp = TempDir::new("sent-room");
        let place = place(&temp);
        place.make().unwrap();
        let mib = 1024 * 1024;
        // Full, by what the core counts.
        let room = || room_with(&place, 8, 32 * mib);
        for id in 1..=8 {
            fs::write(place.file(SentId(id)), "x").unwrap();
        }
        let (mut from, _) = sent(&temp, b"new");
        // What can't be removed makes no room, and the next one goes.
        fs::remove_file(place.file(SentId(1))).unwrap();
        fs::create_dir(place.file(SentId(1))).unwrap();
        let begun = || assert_eq!(names(&place.dir), ["1", "3", "4", "5", "6", "7", "8", "9.part"]);
        assert_eq!(copy(&place, room(), &mut from, 9, NEVER, &begun), (Ok(3), vec![2]));
        assert_eq!(names(&place.dir), ["1", "3", "4", "5", "6", "7", "8", "9"]);
        // None goes for a file that gets no room.
        let (mut from, _) = sent(&temp, b"new");
        assert_eq!(copy(&place, Room::default(), &mut from, 10, NEVER, NOTHING), (Err(NotKept::NoRoom), vec![]));
        assert_eq!(names(&place.dir).len(), 8);
    }

    /// A store that can't be made private, or written to, keeps nothing and
    /// fails nothing else; nor does a session with no store.
    #[test]
    fn a_store_that_cant_be_used_keeps_nothing() {
        let temp = TempDir::new("sent-unusable");
        let good = place(&temp);
        let bad = Place { root: temp.0.join("file"), dir: temp.0.join("file").join("s"), ..good.clone() };
        fs::write(&bad.root, "x").unwrap();
        let (mut from, _) = sent(&temp, b"new");
        assert_eq!(copy(&bad, room_with(&good, 0, 0), &mut from, 1, NEVER, NOTHING).0, Err(NotKept::Failed));
        let mut none = Copier { place: None, room: Room::default(), over: NEVER, gone: &|_| {}, begun: NOTHING };
        assert_eq!(none.copy(&mut from, b"", 0, SentId(1)), Err(NotKept::Failed));
        // Something is in the way of its name.
        good.make().unwrap();
        fs::create_dir(good.file(SentId(1))).unwrap();
        fs::write(good.file(SentId(1)).join("in"), "x").unwrap();
        assert_eq!(copy(&good, room_with(&good, 0, 0), &mut from, 1, NEVER, NOTHING).0, Err(NotKept::Failed));
        assert_eq!(names(&good.dir), ["1"], "what was written of it is gone");
    }

    /// The chores, in turn: an adopted store is listed without what no
    /// entry names, copies are removed, and a store goes whole.
    #[test]
    fn the_chores_are_done_in_turn() {
        let temp = TempDir::new("sent-chores");
        let place = place(&temp);
        place.make().unwrap();
        for name in ["1", "2", "3", "3.part", "9.part", "02", "notes"] {
            fs::write(place.dir.join(name), name).unwrap();
        }
        let (said, heard) = mpsc::channel();
        let mut chores = Chores::default();
        let mut give = |chore| {
            let said = said.clone();
            chores.give(chore, move |tidied| said.send(tidied).unwrap());
        };
        give(Chore::List { place: place.clone(), named: BTreeSet::from([SentId(1), SentId(3), SentId(4)]) });
        give(Chore::Remove { place: place.clone(), ids: vec![SentId(3), SentId(4)] });
        let next = || heard.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let Tidied::Listed { mut files, .. } = next() else {
            panic!("not listed");
        };
        files.sort();
        assert_eq!(files, [(SentId(1), 1), (SentId(3), 1)]);
        assert!(matches!(next(), Tidied::Done));
        for id in [3, 4] {
            assert!(matches!(next(), Tidied::Gone { id: gone, .. } if gone == SentId(id)));
        }
        assert!(matches!(next(), Tidied::Done));
        assert_eq!(names(&place.dir), ["02", "1", "notes"]);
        give(Chore::End { store: Some(place.store.clone()), dir: place.dir.clone() });
        assert!(matches!(next(), Tidied::Ended { .. }) && matches!(next(), Tidied::Done));
        assert!(!place.dir.exists() && place.root.exists());
        assert!(!chores.is_done());
        (0..3).for_each(|_| chores.done());
        assert!(chores.is_done());
    }
}
