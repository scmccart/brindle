//! The pictures of sent files an agent zone holds (OpenSpec change
//! `agents-sent-files`, design decision 7): which thumbnail is read next and
//! which ones are kept, how a copy's pieces are put together, and the one
//! image that is open.
//!
//! A whole pure module (`fcis R1`–`R3`). It holds the pictures' names and
//! sizes, never their pixels, which the zone's entity keeps under the same
//! names (`agent/sent.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Instant;

use gpui::Keystroke;

use crate::agent::transcript::{MAX_SENT_BYTES, Picture, SentCopy, SentFile, SentFiles, SentId, SentState, StoreName};

use super::request_places::HOLD;

/// The longest edge of a thumbnail: its tile's 132 px, twice for a dense
/// screen.
pub const THUMBNAIL_EDGE: u32 = 264;

/// The longest edge the open image is drawn at: what every graphics card
/// takes as one texture, and more than a zone has on nearly any screen.
pub const IMAGE_EDGE: u32 = 4096;

/// What a zone's thumbnails take together.
pub const THUMBNAILS: u64 = 32 * 1024 * 1024;

/// The least a thumbnail is counted as, so that tiny ones are bounded too.
const LEAST: u64 = 16 * 1024;

/// How many thumbnails are remembered as ones that can't be drawn. One past
/// it is only tried again.
const FAILED: usize = 1000;

/// A copy the server keeps, which no other file has the name of: ids are
/// never used again in a store, and a new session has another store.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopyName {
    pub store: StoreName,
    pub id: SentId,
}

/// A sent file that is a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub copy: CopyName,
    pub picture: Picture,
}

impl Shot {
    pub fn of(file: &SentFile) -> Option<Self> {
        match &file.state {
            SentState::There { copy: SentCopy::Kept { store, id, picture: Some(picture) }, .. } => {
                Some(Self { copy: CopyName { store: store.clone(), id: *id }, picture: *picture })
            }
            SentState::There { copy: SentCopy::Kept { picture: None, .. } | SentCopy::NotKept { .. }, .. } | SentState::NotShown { .. } => None,
        }
    }
}

/// The pictures of a send, each with its place among its files.
pub fn shots(files: &SentFiles) -> impl DoubleEndedIterator<Item = (usize, Shot)> + '_ {
    let looked: &[SentFile] = match files {
        SentFiles::Looked { files } => files,
        SentFiles::Looking { .. } => &[],
    };
    looked.iter().enumerate().filter_map(|(index, file)| Some((index, Shot::of(file)?)))
}

/// `width` by `height` with no edge over `edge`, its proportions kept: never
/// larger, and never without a pixel.
pub fn scaled(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= edge {
        return (width, height);
    }
    let fit = |side: u32| u32::try_from((u64::from(side) * u64::from(edge) + u64::from(longest) / 2) / u64::from(longest)).unwrap_or(edge).max(1);
    (fit(width), fit(height))
}

/// What `picture`'s thumbnail is counted as: its pixels' bytes.
fn cost(picture: Picture) -> u64 {
    let (width, height) = scaled(picture.width(), picture.height(), THUMBNAIL_EDGE);
    (u64::from(width) * u64::from(height) * 4).max(LEAST)
}

/// How far a copy has been read. Its answers come one at a time, and each
/// says where its piece starts and how long the copy is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub got: u64,
    /// None before the first answer.
    pub total: Option<u64>,
}

impl Progress {
    /// All of it came.
    pub fn is_whole(&self) -> bool {
        self.total == Some(self.got)
    }
}

/// An answer that doesn't follow the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfStep;

impl Progress {
    /// A piece of `length` bytes from `offset` of a copy of `total`: whether
    /// it was the last. Nothing an answer says makes a copy longer than one
    /// can be, or a read go on without end.
    pub fn take(&mut self, offset: u64, total: u64, length: usize) -> Result<bool, OutOfStep> {
        let length = length as u64;
        let known = self.total.unwrap_or(total);
        let after = self.got.checked_add(length).ok_or(OutOfStep)?;
        let stuck = length == 0 && self.got < total;
        if total != known || total > MAX_SENT_BYTES || offset != self.got || after > total || stuck {
            return Err(OutOfStep);
        }
        *self = Self { got: after, total: Some(total) };
        Ok(after == total)
    }
}

/// A picture's pieces as they come, kept apart so that nothing is copied on
/// the UI thread; its `Debug` says only how much there is.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Pieces(pub Vec<Vec<u8>>);

impl fmt::Debug for Pieces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.iter().map(Vec::len).sum::<usize>())
    }
}

/// How far a thumbnail is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thumbnail {
    /// Not asked for: out of view, behind others, or let go to make room.
    Waiting,
    Loading,
    Shown,
    /// It can't be drawn, or the server no longer keeps it.
    Failed,
}

/// The thumbnail that is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Coming {
    Reading { shot: Shot, progress: Progress, pieces: Pieces },
    Decoding { shot: Shot },
}

impl Coming {
    fn shot(&self) -> &Shot {
        match self {
            Self::Reading { shot, .. } | Self::Decoding { shot } => shot,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    cost: u64,
    /// When it was last in view, by [`Thumbnails::clock`].
    seen: u64,
}

/// The thumbnails of a zone: those wanted, the one that is read or decoded,
/// and those that are drawn, within [`THUMBNAILS`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thumbnails {
    /// Those in view, then those near it.
    wanted: Vec<Shot>,
    coming: Option<Coming>,
    shown: BTreeMap<CopyName, Held>,
    failed: BTreeSet<CopyName>,
    /// Counts the changes of the view.
    clock: u64,
}

impl Thumbnails {
    pub fn state(&self, copy: &CopyName) -> Thumbnail {
        if self.shown.contains_key(copy) {
            Thumbnail::Shown
        } else if self.failed.contains(copy) {
            Thumbnail::Failed
        } else if self.coming.as_ref().is_some_and(|coming| coming.shot().copy == *copy) {
            Thumbnail::Loading
        } else {
            Thumbnail::Waiting
        }
    }

    /// The view changed: `wanted` is in it or near it, the most wanted first.
    /// One that was being read and isn't wanted any more is dropped.
    pub fn want(&mut self, wanted: Vec<Shot>) {
        self.clock += 1;
        for shot in &wanted {
            if let Some(held) = self.shown.get_mut(&shot.copy) {
                held.seen = self.clock;
            }
        }
        if let Some(Coming::Reading { shot, .. }) = &self.coming
            && !wanted.contains(shot)
        {
            self.coming = None;
        }
        self.wanted = wanted;
    }

    fn used(&self) -> u64 {
        self.shown.values().map(|held| held.cost).sum()
    }

    /// Whether `cost` more fits once every thumbnail out of view has gone.
    /// Those in view never make room for each other, or a view with more of
    /// them than fit would read them for ever.
    fn fits(&self, cost: u64) -> bool {
        let staying: u64 = self.shown.values().filter(|held| held.seen == self.clock).map(|held| held.cost).sum();
        staying + cost <= THUMBNAILS
    }

    /// The one being read, and how far it is.
    pub fn reading(&self) -> Option<(SentId, u64)> {
        match &self.coming {
            Some(Coming::Reading { shot, progress, .. }) => Some((shot.copy.id, progress.got)),
            Some(Coming::Decoding { .. }) | None => None,
        }
    }

    /// The next read: of the one being read, else of the first wanted one
    /// that isn't here. None while one is decoded, so the bytes of one alone
    /// are held.
    pub fn next(&mut self) -> Option<(SentId, u64)> {
        match &self.coming {
            Some(Coming::Reading { shot, progress, .. }) => return Some((shot.copy.id, progress.got)),
            Some(Coming::Decoding { .. }) => return None,
            None => {}
        }
        let shot = self.wanted.iter().find(|shot| self.state(&shot.copy) == Thumbnail::Waiting)?.clone();
        if !self.fits(cost(shot.picture)) {
            return None;
        }
        let id = shot.copy.id;
        self.coming = Some(Coming::Reading { shot, progress: Progress::default(), pieces: Pieces::default() });
        Some((id, 0))
    }

    /// A piece of the one being read came: the whole picture to decode, once
    /// it was the last. A piece for one that was dropped is nothing.
    pub fn piece(&mut self, copy: SentId, offset: u64, total: u64, data: Vec<u8>) -> Option<(Shot, Pieces)> {
        let Some(Coming::Reading { shot, progress, pieces }) = &mut self.coming else { return None };
        if shot.copy.id != copy {
            return None;
        }
        match progress.take(offset, total, data.len()) {
            Ok(last) => {
                pieces.0.push(data);
                if !last {
                    return None;
                }
                let (shot, pieces) = (shot.clone(), std::mem::take(pieces));
                self.coming = Some(Coming::Decoding { shot: shot.clone() });
                Some((shot, pieces))
            }
            Err(OutOfStep) => {
                self.fail();
                None
            }
        }
    }

    /// The one that was coming can't be drawn.
    fn fail(&mut self) {
        if let Some(coming) = self.coming.take() {
            if self.failed.len() >= FAILED {
                self.failed.clear();
            }
            self.failed.insert(coming.shot().copy.clone());
        }
    }

    /// The server refused the read: it has failed.
    pub fn refused(&mut self) {
        if let Some(Coming::Reading { .. }) = self.coming {
            self.fail();
        }
    }

    /// The read was lost with the link, or never went: it waits again.
    pub fn lost(&mut self) {
        if let Some(Coming::Reading { .. }) = self.coming {
            self.coming = None;
        }
    }

    /// `copy` was decoded, or can't be: whether its pixels are kept, and the
    /// ones whose are let go for it, those last in view the longest ago.
    pub fn decoded(&mut self, copy: &CopyName, drawn: bool) -> (bool, Vec<CopyName>) {
        let cost = match &self.coming {
            Some(Coming::Decoding { shot }) if shot.copy == *copy => cost(shot.picture),
            Some(Coming::Decoding { .. } | Coming::Reading { .. }) | None => return (false, Vec::new()),
        };
        if !drawn {
            self.fail();
            return (false, Vec::new());
        }
        self.coming = None;
        // The view may have changed while it was decoded.
        if !self.fits(cost) {
            return (false, Vec::new());
        }
        let mut gone = Vec::new();
        let mut used = self.used();
        let mut oldest: Vec<(u64, CopyName)> =
            self.shown.iter().filter(|(_, held)| held.seen != self.clock).map(|(copy, held)| (held.seen, copy.clone())).collect();
        oldest.sort();
        for (_, old) in oldest {
            if used + cost <= THUMBNAILS {
                break;
            }
            used -= self.shown.remove(&old).map_or(0, |held| held.cost);
            gone.push(old);
        }
        let wanted = self.wanted.iter().any(|shot| shot.copy == *copy);
        let seen = if wanted { self.clock } else { self.clock.saturating_sub(1) };
        self.shown.insert(copy.clone(), Held { cost, seen });
        (true, gone)
    }
}

/// Whether the person has seen that the image view is gone, for the keys
/// they press. Brindle closes it by itself when a request comes, and a key
/// that was meant for the picture would then reach the conversation: Escape,
/// which closes the view, stops the turn there. So the view's keys do nothing
/// until it has been gone from the screen for [`HOLD`], as a click on a
/// request does nothing until its button has been there as long
/// ([`super::RequestPlaces`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewGone {
    /// It is open, or the person closed it: a key is meant for what shows.
    #[default]
    Known,
    /// Brindle closed it, and no frame without it was drawn yet.
    Undrawn,
    /// The first frame without it was drawn then.
    Since(Instant),
}

impl ViewGone {
    /// A frame without the view was drawn at `now`.
    pub fn drawn(&mut self, now: Instant) {
        if *self == Self::Undrawn {
            *self = Self::Since(now);
        }
    }

    /// Whether `key`, pressed at `now`, was meant for the picture.
    pub fn holds_back(self, key: &Keystroke, now: Instant) -> bool {
        let unseen = match self {
            Self::Known => false,
            Self::Undrawn => true,
            Self::Since(from) => now.saturating_duration_since(from) < HOLD,
        };
        unseen && is_the_views(key)
    }
}

/// Whether the image view answers `key`: its own keys (`default_bindings` of
/// `brindle-ui`), those that press its buttons, and Tab, which goes round
/// them and would go on to a request's button.
fn is_the_views(key: &Keystroke) -> bool {
    let held = key.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return false;
    }
    // `<` and `>` by what is typed, whatever keys make them.
    let typed = key.key_char.as_deref().unwrap_or(&key.key);
    matches!(typed, "<" | ">") || matches!(key.key.as_str(), "escape" | "left" | "right" | "enter" | "space" | "tab" | "<" | ">")
}

/// What the image view shows of its picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageState {
    Loading { progress: Progress, pieces: Pieces },
    /// All of it came, and it is being decoded.
    Decoding,
    Shown,
    /// Why it can't be shown, in words.
    Failed(String),
}

/// The open image. That one is open, and which, is the zone's sheet
/// ([`super::ZoneSheet::Image`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenImage {
    pub shot: Shot,
    pub state: ImageState,
    /// Its place among the images of the conversation that the zone holds,
    /// from 1, and how many there are.
    pub at: usize,
    pub of: usize,
}

impl OpenImage {
    pub fn new(shot: Shot, (at, of): (usize, usize)) -> Self {
        Self { shot, state: ImageState::Loading { progress: Progress::default(), pieces: Pieces::default() }, at, of }
    }

    /// Its next read, while it is loading.
    pub fn next(&self) -> Option<(SentId, u64)> {
        match &self.state {
            ImageState::Loading { progress, .. } => Some((self.shot.copy.id, progress.got)),
            ImageState::Decoding | ImageState::Shown | ImageState::Failed(_) => None,
        }
    }

    /// A piece of it came: all of them to decode, once it was the last.
    pub fn piece(&mut self, offset: u64, total: u64, data: Vec<u8>) -> Option<Pieces> {
        let ImageState::Loading { progress, pieces } = &mut self.state else { return None };
        match progress.take(offset, total, data.len()) {
            Ok(last) => {
                pieces.0.push(data);
                if !last {
                    return None;
                }
                let pieces = std::mem::take(pieces);
                self.state = ImageState::Decoding;
                Some(pieces)
            }
            Err(OutOfStep) => {
                self.state = ImageState::Failed(super::attach::UNREADABLE_ANSWER.into());
                None
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::agent::transcript::{ImageType, Original, SentPath};

    pub fn store(last: char) -> StoreName {
        StoreName::new(&format!("20261223-000000000000000{last}")).expect("a store's name")
    }

    /// A sent file at `path` of which copy `id` is kept, a picture of `size`
    /// when it has one.
    pub fn kept(path: &str, id: u64, size: Option<(u32, u32)>) -> SentFile {
        let picture = size.and_then(|(width, height)| Picture::new(ImageType::Png, width, height));
        let copy = SentCopy::Kept { store: store('1'), id: SentId(id), picture };
        SentFile::new(SentPath::new(path), SentState::There { original: Original { path: Some(path.into()), bytes: 10, modified: Some(1) }, copy })
    }

    fn shot(id: u64) -> Shot {
        Shot::of(&kept("/p/a.png", id, Some((264, 264)))).expect("a picture")
    }

    fn wide(ids: std::ops::Range<u64>) -> Vec<Shot> {
        ids.map(shot).collect()
    }

    /// Reads and decodes the next one: its id, whether it was kept, and what
    /// went for it.
    fn load(thumbnails: &mut Thumbnails) -> Option<(u64, bool, Vec<u64>)> {
        let (id, offset) = thumbnails.next()?;
        let (shot, _) = thumbnails.piece(id, offset, 3, vec![1, 2, 3]).expect("whole");
        let (kept, gone) = thumbnails.decoded(&shot.copy, true);
        Some((id.0, kept, gone.into_iter().map(|copy| copy.id.0).collect()))
    }

    #[test]
    fn a_picture_keeps_its_proportions_and_is_never_enlarged() {
        assert_eq!(scaled(600, 300, 264), (264, 132));
        assert_eq!(scaled(300, 600, 264), (132, 264));
        assert_eq!(scaled(100, 264, 264), (100, 264));
        assert_eq!(scaled(1, 1, 264), (1, 1));
        assert_eq!(scaled(50_000_000, 1, 264), (264, 1));
        assert_eq!(scaled(u32::MAX, u32::MAX, 4096), (4096, 4096));
    }

    /// The bound, on both sides, counted from the frame that showed the view
    /// gone and not from its closing; and the keys it is about.
    #[test]
    fn a_key_of_the_views_is_held_back_until_it_was_seen_to_go() {
        let key = |said: &'static str| Keystroke::parse(said).expect("a key");
        let start = Instant::now();
        let after = |ms| start + std::time::Duration::from_millis(ms);
        let mut gone = ViewGone::Known;
        gone.drawn(start);
        assert_eq!(gone, ViewGone::Known, "the person closed it");
        assert!(!gone.holds_back(&key("escape"), start));
        gone = ViewGone::Undrawn;
        assert!(gone.holds_back(&key("escape"), after(10_000)), "it is still on the screen");
        gone.drawn(after(1000));
        gone.drawn(after(1400));
        for said in ["escape", "enter", "space", "left", "right", "tab", "shift-tab", "<", ">"] {
            assert!(gone.holds_back(&key(said), after(1000)) && gone.holds_back(&key(said), after(1499)), "{said}");
            assert!(!gone.holds_back(&key(said), after(1500)), "{said}");
        }
        for said in ["a", "ctrl-c", "up", "backspace", "ctrl-enter", "alt-left", "f1", ","] {
            assert!(!gone.holds_back(&key(said), after(1000)), "{said} was never the picture's");
        }
    }

    /// The server's answers are taken one after another, whatever they say.
    #[test]
    fn an_answer_out_of_step_ends_the_read() {
        let mut progress = Progress::default();
        assert_eq!(progress.take(0, 5, 3), Ok(false));
        for (offset, total, length) in [(0, 5, 3), (4, 5, 1), (3, 6, 1), (3, 5, 3), (3, 5, 0), (3, u64::MAX, 1)] {
            assert_eq!(progress.take(offset, total, length), Err(OutOfStep), "{offset} {total} {length}");
        }
        assert_eq!(progress.take(3, 5, 2), Ok(true));
        assert_eq!(Progress::default().take(0, 0, 0), Ok(true), "an empty file is whole at once");
        assert_eq!(Progress::default().take(0, MAX_SENT_BYTES + 1, 1), Err(OutOfStep));
        assert_eq!(Progress::default().take(0, 1, 0), Err(OutOfStep), "it would be asked for ever");
    }

    /// What is in view is read first, one at a time, and what is near it
    /// after that.
    #[test]
    fn one_is_read_at_a_time_the_ones_in_view_first() {
        let mut thumbnails = Thumbnails::default();
        assert_eq!(thumbnails.next(), None);
        thumbnails.want(vec![shot(5), shot(6), shot(1)]);
        assert_eq!(thumbnails.next(), Some((SentId(5), 0)));
        assert_eq!(thumbnails.next(), Some((SentId(5), 0)), "the same one until its piece comes");
        assert_eq!(thumbnails.state(&shot(5).copy), Thumbnail::Loading);
        assert_eq!(thumbnails.piece(SentId(5), 0, 4, vec![1, 2]), None);
        assert_eq!(thumbnails.next(), Some((SentId(5), 2)));
        assert!(thumbnails.piece(SentId(5), 2, 4, vec![3, 4]).is_some());
        assert_eq!(thumbnails.next(), None, "nothing is read while one is decoded");
        assert_eq!(thumbnails.decoded(&shot(5).copy, true), (true, Vec::new()));
        assert_eq!(thumbnails.state(&shot(5).copy), Thumbnail::Shown);
        assert_eq!(load(&mut thumbnails).map(|loaded| loaded.0), Some(6));
        assert_eq!(load(&mut thumbnails).map(|loaded| loaded.0), Some(1));
        assert_eq!(thumbnails.next(), None);
    }

    /// Scrolled past before it came: its read is given up, and what it had is
    /// dropped.
    #[test]
    fn a_picture_scrolled_past_is_dropped() {
        let mut thumbnails = Thumbnails::default();
        thumbnails.want(vec![shot(1)]);
        thumbnails.next();
        thumbnails.want(vec![shot(2)]);
        assert_eq!(thumbnails.state(&shot(1).copy), Thumbnail::Waiting);
        assert_eq!(thumbnails.piece(SentId(1), 0, 3, vec![1, 2, 3]), None);
        assert_eq!(thumbnails.next(), Some((SentId(2), 0)));
        assert_eq!(thumbnails.piece(SentId(1), 0, 3, vec![1, 2, 3]), None, "the late answer isn't the new one's");
        // One that is being decoded is kept: the work is nearly done.
        thumbnails.piece(SentId(2), 0, 1, vec![1]);
        thumbnails.want(vec![shot(3)]);
        assert_eq!(thumbnails.next(), None);
        assert_eq!(thumbnails.decoded(&shot(2).copy, true), (true, Vec::new()));
        assert_eq!(thumbnails.next(), Some((SentId(3), 0)));
    }

    /// The spec's "Many images": scrolled from end to end, the thumbnails
    /// stay within their bound, and one scrolled back to is read again.
    #[test]
    fn many_pictures_stay_within_the_bound() {
        let mut thumbnails = Thumbnails::default();
        for top in 0..200 {
            thumbnails.want(wide(top..top + 5));
            while let Some((_, kept, _)) = load(&mut thumbnails) {
                assert!(kept);
                assert!(thumbnails.used() <= THUMBNAILS);
            }
        }
        assert!(thumbnails.used() > THUMBNAILS / 2);
        assert_eq!(thumbnails.state(&shot(0).copy), Thumbnail::Waiting, "the first went first");
        thumbnails.want(wide(0..5));
        let (id, kept, gone) = load(&mut thumbnails).expect("read again");
        assert!((id, kept) == (0, true) && gone.len() == 1 && gone[0] > 5, "{gone:?}");
    }

    /// More pictures in view than fit: as many as fit are drawn, and the zone
    /// doesn't read the rest over and over.
    #[test]
    fn a_view_with_more_than_fit_settles() {
        let mut thumbnails = Thumbnails::default();
        thumbnails.want(wide(0..500));
        let mut loaded = 0;
        while let Some((_, kept, gone)) = load(&mut thumbnails) {
            assert!(kept && gone.is_empty());
            loaded += 1;
        }
        assert_eq!(loaded, THUMBNAILS / (264 * 264 * 4));
        thumbnails.want(wide(0..500));
        assert_eq!(thumbnails.next(), None);
        // Tiny ones are counted too.
        let tiny = |id| Shot::of(&kept("/p/a.png", id, Some((1, 1)))).expect("a picture");
        assert_eq!(cost(tiny(1).picture), LEAST);
    }

    /// A picture that can't be drawn, or that the server refuses, isn't tried
    /// again; one that was lost with the link is.
    #[test]
    fn a_failed_picture_isnt_read_again_and_a_lost_one_is() {
        let mut thumbnails = Thumbnails::default();
        thumbnails.want(wide(1..5));
        thumbnails.next();
        thumbnails.lost();
        assert_eq!(thumbnails.next(), Some((SentId(1), 0)));
        thumbnails.refused();
        assert_eq!(thumbnails.state(&shot(1).copy), Thumbnail::Failed);
        assert_eq!(thumbnails.next(), Some((SentId(2), 0)));
        let (failing, _) = thumbnails.piece(SentId(2), 0, 1, vec![1]).expect("whole");
        assert_eq!(thumbnails.decoded(&failing.copy, false), (false, Vec::new()));
        assert_eq!(thumbnails.state(&shot(2).copy), Thumbnail::Failed);
        assert_eq!(thumbnails.next(), Some((SentId(3), 0)));
        assert_eq!(thumbnails.piece(SentId(3), 1, 9, vec![1]), None, "out of step");
        assert_eq!(thumbnails.state(&shot(3).copy), Thumbnail::Failed);
        assert_eq!(thumbnails.next(), Some((SentId(4), 0)));
        assert_eq!(thumbnails.decoded(&shot(9).copy, true), (false, Vec::new()), "one that nobody asked for");
    }
}
