//! What room the copies of the files agents sent have, and which of them go
//! (OpenSpec change `agents-sent-files`, design decisions 2 to 4).
//!
//! - **A session keeps at most [`SESSION_ROOM`], and a core [`HOST_ROOM`]
//!   for all its sessions.** The files are the agents', so a session makes
//!   room at its own cost alone: the copies of its older sends go, the
//!   oldest first, never a newer one's and never another session's. One that
//!   finds the host full gets no room.
//! - **What isn't known is counted as full.** Threads write, remove, and
//!   list the copies, and can be held by the system for as long as it likes.
//!   So what a look may still write is counted from its start
//!   ([`Copies::begin`]), a copy until its file is gone ([`Copies::gone`]),
//!   and a store whose directory wasn't listed yet as a full one. The bounds
//!   hold whatever the threads do.
//! - **A number says how old a copy is.** A session's copies are numbered in
//!   the order of its sends ([`SentStore::take`]), so "older" is "lower".
//!   Those of a conversation loaded again are numbered together, oldest
//!   first, and copied newest first ([`by_age`]): whatever is there when one
//!   is copied is newer than it, so it removes nothing.
//!
//! [`SentStore::take`]: crate::acp::reduce::SentStore::take
//!
//! A whole pure module (`fcis` R1–R3; `PURE_MODULES`): `sent_files.rs` and
//! `sent_copies.rs` do what it says.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use brindle_transcript::{MAX_SENT_BYTES, SentId, StoreName, Thread};

use crate::acp::reduce::ToLookAt;

/// The most one session's copies take together.
pub const SESSION_ROOM: u64 = 256 * 1024 * 1024;

/// The most the copies of all of a core's sessions take together: sixteen
/// full sessions. More than every look at once may still write, so that
/// stuck ones leave room for the others.
pub const HOST_ROOM: u64 = 4 * 1024 * 1024 * 1024;

const _: () = assert!((super::looks::MAX_SLOW + super::looks::MAX_LOOKS) as u64 * SESSION_ROOM < HOST_ROOM);

/// Whose files are copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// A call's, which is newer than every send before it.
    Now,
    /// A conversation's that was loaded again.
    Before,
}

/// The entries of a conversation loaded again, `entries`, from the oldest to
/// the newest: a subagent's before the main conversation's, whose end the
/// user sees first.
pub fn by_age(mut entries: Vec<ToLookAt>) -> Vec<ToLookAt> {
    entries.sort_by_key(|look| (look.thread == Thread::Main, look.entry));
    entries
}

/// Every session's copies, by the name of its store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copies {
    stores: BTreeMap<StoreName, Held>,
}

/// A session's copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Held {
    files: Files,
    /// What a look that goes on may write.
    writing: Option<Writing>,
    /// Whether anything may be in its directory.
    used: bool,
    end: End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Files {
    /// Its directory isn't listed yet: an adopted session's.
    Unknown,
    Known(BTreeMap<SentId, File>),
}

impl Default for Files {
    fn default() -> Self {
        Self::Known(BTreeMap::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct File {
    bytes: u64,
    /// It is being removed, or couldn't be.
    leaving: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Writing {
    first: SentId,
    files: usize,
    bytes: u64,
}

/// Whether the session is over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum End {
    #[default]
    Lives,
    Over,
    /// Its directory is being removed.
    Removing,
}

impl Held {
    /// What is counted of it.
    fn bytes(&self) -> u64 {
        let kept = match &self.files {
            Files::Unknown => SESSION_ROOM,
            Files::Known(files) => files.values().map(|file| file.bytes).sum(),
        };
        kept + self.writing.map_or(0, |writing| writing.bytes)
    }
}

impl Copies {
    /// A new session's store, with nothing in it.
    pub fn fresh(&mut self, store: StoreName) {
        self.stores.entry(store).or_default();
    }

    /// An adopted session's, whose directory is to be listed.
    pub fn adopted(&mut self, store: StoreName) {
        let held = Held { files: Files::Unknown, used: true, ..Held::default() };
        self.stores.insert(store, held);
    }

    /// The copies found in an adopted session's directory.
    pub fn listed(&mut self, store: &StoreName, found: impl IntoIterator<Item = (SentId, u64)>) {
        if let Some(held) = self.stores.get_mut(store) {
            let file = |(id, bytes)| (id, File { bytes, leaving: false });
            held.files = Files::Known(found.into_iter().map(file).collect());
        }
    }

    /// Whether files can be copied there now: it is known what is in it, and
    /// no other look writes to it.
    pub fn is_ready(&self, store: &StoreName) -> bool {
        self.stores.get(store).is_some_and(|held| match held.files {
            Files::Known(_) => held.writing.is_none(),
            Files::Unknown => false,
        })
    }

    /// A look at `files` files begins, whose copies are numbered from
    /// `first`: the room it has, which is counted as taken until
    /// [`Copies::done`].
    pub fn begin(&mut self, store: &StoreName, first: SentId, files: usize, sent: Sent) -> Room {
        let all: u64 = self.stores.values().map(Held::bytes).sum();
        let Some(held) = self.stores.get_mut(store) else {
            return Room::default();
        };
        let free = SESSION_ROOM.saturating_sub(held.bytes()).min(HOST_ROOM.saturating_sub(all));
        let older = match &held.files {
            Files::Unknown => VecDeque::new(),
            Files::Known(files) => {
                let of = |leaving: bool| {
                    files
                        .iter()
                        .filter(move |(id, file)| {
                            file.leaving == leaving && (leaving || (sent == Sent::Now && **id < first))
                        })
                        .map(|(id, file)| (*id, file.bytes))
                };
                of(true).chain(of(false)).collect()
            }
        };
        // What it writes in the place of an older one is counted with that
        // one until it is gone.
        let bytes = free.min((files as u64).saturating_mul(MAX_SENT_BYTES));
        held.used = true;
        held.writing = Some(Writing { first, files, bytes });
        Room { free, older }
    }

    /// A look kept copy `id`, of `bytes`.
    pub fn kept(&mut self, store: &StoreName, id: SentId, bytes: u64) {
        if let Some(files) = self.files_mut(store) {
            files.insert(id, File { bytes, leaving: false });
        }
    }

    /// Copy `id` is no longer on the disk.
    pub fn gone(&mut self, store: &StoreName, id: SentId) {
        if let Some(files) = self.files_mut(store) {
            files.remove(&id);
        }
    }

    /// The look at `store`'s files is over.
    pub fn done(&mut self, store: &StoreName) {
        if let Some(held) = self.stores.get_mut(store) {
            held.writing = None;
        }
    }

    /// The copies that no entry names any more, `named` being those that one
    /// does: to be removed, and counted until they are gone. Those that a
    /// look writes aren't named yet.
    pub fn unnamed(&mut self, store: &StoreName, named: &BTreeSet<SentId>) -> Vec<SentId> {
        let writing = self.stores.get(store).and_then(|held| held.writing);
        let written = |id: SentId| {
            writing.is_some_and(|look| id >= look.first && id.0 - look.first.0 < look.files as u64)
        };
        let Some(files) = self.files_mut(store) else {
            return Vec::new();
        };
        let mut leaving = Vec::new();
        for (id, file) in files.iter_mut().filter(|(id, _)| !named.contains(id) && !written(**id)) {
            if !file.leaving {
                file.leaving = true;
                leaving.push(*id);
            }
        }
        leaving
    }

    /// The session of `store` is over.
    pub fn over(&mut self, store: &StoreName) {
        if let Some(held) = self.stores.get_mut(store)
            && held.end == End::Lives
        {
            held.end = End::Over;
        }
    }

    /// The stores to remove now: those whose session is over, once nothing
    /// is written to them any more.
    pub fn removals(&mut self) -> Vec<StoreName> {
        self.stores.retain(|_, held| held.used || held.end != End::Over);
        let over = self.stores.iter_mut().filter(|(_, held)| held.end == End::Over && held.writing.is_none());
        over.map(|(name, held)| {
            held.end = End::Removing;
            name.clone()
        })
        .collect()
    }

    /// The directory of `store` was removed, or couldn't be, which the next
    /// sweep tries again.
    pub fn removed(&mut self, store: &StoreName) {
        self.stores.remove(store);
    }

    /// Whether `store` is a session's here, or was one's and isn't gone yet.
    pub fn has(&self, store: &StoreName) -> bool {
        self.stores.contains_key(store)
    }

    fn files_mut(&mut self, store: &StoreName) -> Option<&mut BTreeMap<SentId, File>> {
        match &mut self.stores.get_mut(store)?.files {
            Files::Known(files) => Some(files),
            Files::Unknown => None,
        }
    }
}

/// The room that one look's copies have, as its thread uses it up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Room {
    free: u64,
    /// The copies that may go for it, in the order they do, with their sizes.
    older: VecDeque<(SentId, u64)>,
}

/// What a file needs before it is copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Nothing: it fits.
    Fits,
    /// This older copy is to go first.
    Remove(SentId),
    /// There is no room for it, whatever goes.
    NoRoom,
}

impl Room {
    /// What a file of `bytes` needs now. No copy goes for a file that
    /// wouldn't fit without all of them either.
    pub fn need(&self, bytes: u64) -> Need {
        if bytes <= self.free {
            return Need::Fits;
        }
        let most = self.older.iter().fold(self.free, |most, (_, bytes)| most.saturating_add(*bytes));
        match self.older.front() {
            Some((id, _)) if bytes <= most => Need::Remove(*id),
            Some(_) | None => Need::NoRoom,
        }
    }

    /// The copy [`Need::Remove`] named is `gone`, or couldn't be removed.
    pub fn removed(&mut self, gone: bool) {
        if let Some((_, bytes)) = self.older.pop_front()
            && gone
        {
            self.free = self.free.saturating_add(bytes);
        }
    }

    /// A file of `bytes` was kept.
    pub fn take(&mut self, bytes: u64) {
        self.free = self.free.saturating_sub(bytes);
    }
}

#[cfg(test)]
mod tests {
    use brindle_transcript::{EntryId, ThreadId};

    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn store(n: u64) -> StoreName {
        StoreName::new(&format!("20261223-{n:016x}")).unwrap()
    }

    fn ids(ids: &[u64]) -> BTreeSet<SentId> {
        ids.iter().copied().map(SentId).collect()
    }

    /// What a thread does with `room` for a file: the copies it removes, and
    /// whether the file is kept.
    fn copy(room: &mut Room, bytes: u64) -> (Vec<u64>, bool) {
        let mut removed = Vec::new();
        loop {
            match room.need(bytes) {
                Need::Fits => {
                    room.take(bytes);
                    return (removed, true);
                }
                Need::Remove(id) => {
                    removed.push(id.0);
                    room.removed(true);
                }
                Need::NoRoom => return (removed, false),
            }
        }
    }

    /// A send of `files` in `store`, numbered from `first`: what was
    /// removed for it, and which of its files were kept.
    fn send(copies: &mut Copies, store: &StoreName, first: u64, files: &[u64], sent: Sent) -> (Vec<u64>, Vec<bool>) {
        let mut room = copies.begin(store, SentId(first), files.len(), sent);
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        for (id, bytes) in (first..).zip(files) {
            let (gone, fits) = copy(&mut room, *bytes);
            gone.iter().for_each(|id| copies.gone(store, SentId(*id)));
            removed.extend(gone);
            if fits {
                copies.kept(store, SentId(id), *bytes);
            }
            kept.push(fits);
            assert!(copies.stores[store].bytes() <= 2 * SESSION_ROOM);
        }
        copies.done(store);
        assert!(copies.stores[store].bytes() <= SESSION_ROOM);
        (removed, kept)
    }

    /// The spec's "Making room": the oldest sends' copies go, only as many
    /// as are needed.
    #[test]
    fn a_send_makes_room_by_the_oldest_copies() {
        let mut copies = Copies::default();
        let store = store(1);
        copies.fresh(store.clone());
        for first in [1, 2, 3, 4, 5] {
            assert_eq!(send(&mut copies, &store, first, &[50 * MIB], Sent::Now), (vec![], vec![true]));
        }
        assert_eq!(send(&mut copies, &store, 6, &[20 * MIB], Sent::Now), (vec![1], vec![true]));
        // 6 MiB and the 30 that are left of the first's place.
        assert_eq!(send(&mut copies, &store, 7, &[36 * MIB], Sent::Now), (vec![], vec![true]));
        assert_eq!(send(&mut copies, &store, 8, &[MIB, 49 * MIB, 50 * MIB], Sent::Now), (vec![2, 3], vec![true; 3]));
    }

    /// The spec's "A send larger than the room": its files in order, until
    /// the room is used up, and never its own copies for its own.
    #[test]
    fn a_send_larger_than_the_room_keeps_its_first_files() {
        let mut copies = Copies::default();
        let store = store(1);
        copies.fresh(store.clone());
        assert_eq!(send(&mut copies, &store, 1, &[30 * MIB], Sent::Now).1, [true]);
        let (removed, kept) = send(&mut copies, &store, 2, &[40 * MIB; 10], Sent::Now);
        assert_eq!((removed, kept), (vec![1], [vec![true; 6], vec![false; 4]].concat()));
        // A smaller file after them still has the 16 MiB left.
        let mut room = copies.begin(&store, SentId(12), 1, Sent::Before);
        assert_eq!(copy(&mut room, 17 * MIB), (vec![], false));
        assert_eq!(copy(&mut room, 16 * MIB), (vec![], true));
    }

    /// A file that wouldn't fit without every older copy leaves them all.
    #[test]
    fn nothing_goes_for_a_file_that_gets_no_room() {
        let mut room = Room { free: 10, older: VecDeque::from([(SentId(1), 5), (SentId(2), 5)]) };
        assert_eq!(copy(&mut room, 21), (vec![], false));
        assert_eq!(copy(&mut room, 20), (vec![1, 2], true));
        // One that can't be removed makes no room, and the next is tried.
        let mut room = Room { free: 0, older: VecDeque::from([(SentId(1), 5), (SentId(2), 5)]) };
        assert_eq!(room.need(5), Need::Remove(SentId(1)));
        room.removed(false);
        assert_eq!(copy(&mut room, 5), (vec![2], true));
        assert_eq!(room.need(1), Need::NoRoom);
        assert_eq!(room.need(0), Need::Fits, "an empty file always fits");
    }

    /// The spec's "Many old sends loaded again": copied newest first, the
    /// newest sends have the room and an older one never takes it from them.
    #[test]
    fn a_reload_keeps_the_newest_sends_and_removes_none_for_an_older_one() {
        let mut copies = Copies::default();
        let store = store(1);
        copies.fresh(store.clone());
        let look = |thread, entry| ToLookAt { thread, entry: EntryId(entry), paths: Vec::new() };
        let child = |n| Thread::Child(ThreadId(n));
        let found = vec![look(Thread::Main, 3), look(Thread::Main, 40), look(child(2), 7), look(child(1), 90)];
        let aged = by_age(found);
        let order: Vec<_> = aged.iter().map(|look| (look.thread, look.entry.0)).collect();
        assert_eq!(order, [(child(2), 7), (child(1), 90), (Thread::Main, 3), (Thread::Main, 40)]);

        // Twenty sends of 50 MiB, numbered from the oldest.
        for first in (1..=20).rev() {
            let (removed, kept) = send(&mut copies, &store, first, &[50 * MIB], Sent::Before);
            assert_eq!((removed, kept), (vec![], vec![first > 15]), "{first}");
        }
        // A call since is newer than all of them, and takes the oldest's.
        assert_eq!(send(&mut copies, &store, 21, &[50 * MIB], Sent::Now), (vec![16], vec![true]));
        // And an entry that is still to be copied takes nothing of either.
        assert_eq!(send(&mut copies, &store, 4, &[50 * MIB], Sent::Before), (vec![], vec![false]));
    }

    /// The spec's "Another session is full": the host's bound is kept by
    /// whoever comes, and nobody's copies but one's own ever go.
    #[test]
    fn a_full_host_gives_no_room_and_takes_no_other_sessions_copies() {
        let mut copies = Copies::default();
        let full = HOST_ROOM / SESSION_ROOM;
        for n in 0..full {
            copies.fresh(store(n));
            assert_eq!(send(&mut copies, &store(n), 1, &[SESSION_ROOM / 8; 8], Sent::Now), (vec![], vec![true; 8]));
        }
        let before = copies.clone();
        copies.fresh(store(99));
        assert_eq!(send(&mut copies, &store(99), 1, &[1, 0], Sent::Now), (vec![], vec![false, true]));
        for n in 0..full {
            assert_eq!(copies.stores[&store(n)], before.stores[&store(n)]);
        }
        // One that is full still makes room at its own cost.
        assert_eq!(send(&mut copies, &store(3), 9, &[MIB], Sent::Now), (vec![1], vec![true]));
        // Once a session is gone from the disk, there is room again.
        copies.over(&store(5));
        assert_eq!(copies.removals(), [store(5)]);
        assert_eq!(copies.begin(&store(99), SentId(3), 1, Sent::Now).need(32 * MIB), Need::NoRoom);
        copies.done(&store(99));
        copies.removed(&store(5));
        assert_eq!(send(&mut copies, &store(99), 4, &[MIB], Sent::Now), (vec![], vec![true]));
    }

    /// Looks that are stuck are counted at the most they may still write,
    /// and leave room for another's.
    #[test]
    fn what_a_look_may_still_write_is_counted_from_its_start() {
        let mut copies = Copies::default();
        let stuck = (super::super::looks::MAX_SLOW + super::super::looks::MAX_LOOKS) as u64;
        for n in 0..stuck {
            copies.fresh(store(n));
            copies.begin(&store(n), SentId(1), 20, Sent::Now);
            assert!(!copies.is_ready(&store(n)));
        }
        assert_eq!(copies.stores.values().map(Held::bytes).sum::<u64>(), stuck * SESSION_ROOM);
        copies.fresh(store(50));
        assert_eq!(copies.begin(&store(50), SentId(1), 1, Sent::Now).free, SESSION_ROOM);
        assert_eq!(copies.stores[&store(50)].bytes(), MAX_SENT_BYTES, "of one file");
    }

    /// What is trimmed, cleared or cut by a rewind goes, but for what a look
    /// writes, which no entry names yet; and it is counted until it is gone.
    #[test]
    fn copies_that_no_entry_names_go() {
        let mut copies = Copies::default();
        let store = store(1);
        copies.fresh(store.clone());
        send(&mut copies, &store, 1, &[MIB; 4], Sent::Now);
        let mut room = copies.begin(&store, SentId(5), 2, Sent::Now);
        copy(&mut room, MIB);
        copies.kept(&store, SentId(5), MIB);
        assert_eq!(copies.unnamed(&store, &ids(&[2, 4])), [SentId(1), SentId(3)]);
        assert_eq!(copies.unnamed(&store, &ids(&[2])), [SentId(4)], "each once");
        copies.done(&store);
        assert_eq!(copies.stores[&store].bytes(), 5 * MIB);
        assert_eq!(copies.unnamed(&store, &ids(&[2])), [SentId(5)], "its entry was never added");
        for id in [1, 3, 4, 5] {
            copies.gone(&store, SentId(id));
        }
        assert_eq!(copies.stores[&store].bytes(), MIB);
        // One that couldn't be removed is the first to go for room, for an
        // old entry's files too.
        copies.unnamed(&store, &ids(&[]));
        let room = copies.begin(&store, SentId(1), 1, Sent::Before);
        assert_eq!(room.older, [(SentId(2), MIB)]);
    }

    /// An adopted session is counted as full until its directory was
    /// listed, and nothing is copied there before.
    #[test]
    fn an_adopted_store_is_full_until_it_was_listed() {
        let mut copies = Copies::default();
        let store = store(1);
        assert!(!copies.is_ready(&store));
        copies.adopted(store.clone());
        assert!(!copies.is_ready(&store) && copies.has(&store));
        assert_eq!(copies.stores[&store].bytes(), SESSION_ROOM);
        copies.listed(&store, [(SentId(3), MIB), (SentId(7), 2 * MIB)]);
        assert!(copies.is_ready(&store));
        assert_eq!(copies.stores[&store].bytes(), 3 * MIB);
        assert_eq!(copies.unnamed(&store, &ids(&[7])), [SentId(3)]);
    }

    /// The spec's "The session ends": its directory goes once nothing is
    /// written there, once, and one that never had a copy has none.
    #[test]
    fn a_store_goes_when_its_session_is_over_and_no_look_writes_to_it() {
        let mut copies = Copies::default();
        copies.fresh(store(1));
        copies.fresh(store(2));
        copies.begin(&store(1), SentId(1), 1, Sent::Now);
        assert_eq!(copies.removals(), []);
        copies.over(&store(1));
        copies.over(&store(2));
        assert_eq!(copies.removals(), [], "one is written to, one never was used");
        assert!(copies.has(&store(1)) && !copies.has(&store(2)));
        copies.done(&store(1));
        assert_eq!(copies.removals(), [store(1)]);
        copies.over(&store(1));
        assert_eq!(copies.removals(), [], "once");
        copies.removed(&store(1));
        assert_eq!(copies, Copies::default());
    }
}
