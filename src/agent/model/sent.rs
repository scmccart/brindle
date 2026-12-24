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

use std::collections::BTreeSet;

use brindle_term_core::shell_integration::PathStyle;

use crate::agent::transcript::{Entry, EntryId, SentFiles, SentState};
use crate::directory_palette;

use super::{ChatModel, Shown, Splice, Which};

/// Where the agent that sent the files runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the machine Brindle runs on: a file's folder is on this computer.
    Here,
    /// On a remote: a file's folder isn't on this computer, so a row names
    /// the host and the path there, and is no link.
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
    /// The real path to show in its folder when the row is pressed: only for
    /// a file of this machine that is there and whose real path is plain.
    pub show: Option<String>,
    /// The path in full, for the row's tooltip (on a remote with its host).
    pub tip: String,
}

/// The line over the rows: how many files were sent.
pub fn heading(files: &SentFiles) -> String {
    let count = files.len();
    format!("Sent {count} file{}", if count == 1 { "" } else { "s" })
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
                index,
                name: file.name.clone(),
                description: Some(LOOKING.to_string()),
                under: None,
                error: false,
                show: None,
                tip: tip(place, &file.path),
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
                    let (under, show) = match place {
                        Place::Here => (None, original.path.clone()),
                        Place::Remote { .. } => (Some(tip.clone()), None),
                    };
                    SentRow {
                        index,
                        name: file.name.clone(),
                        description: Some(crate::agent::model::size(original.bytes)),
                        under,
                        error: false,
                        show,
                        tip,
                    }
                }
                SentState::NotShown { why } => SentRow {
                    index,
                    name: file.name.clone(),
                    description: None,
                    under: Some(why.words().to_string()),
                    error: true,
                    show: None,
                    tip: tip(place, &file.path),
                },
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

/// What the last try to show each file found wrong with it, in words.
#[derive(Clone, Debug, Default)]
pub(super) struct SentNotes(Vec<(SentAt, String)>);

impl SentNotes {
    /// Another conversation's log is in place: its entries aren't those the
    /// notes are of.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }

    /// `at` was tried: `note` in place of what was said of it. Whether that
    /// changed anything.
    fn tried(&mut self, at: SentAt, note: Option<String>) -> bool {
        let old = self.0.iter().position(|(own, _)| *own == at).map(|held| self.0.swap_remove(held).1);
        let changed = old != note;
        self.0.extend(note.map(|note| (at, note)));
        changed
    }

    fn of(&self, at: &SentAt) -> Option<&str> {
        self.0.iter().find(|(own, _)| own == at).map(|(_, note)| note.as_str())
    }
}

impl ChatModel {
    /// The rows of sent-files entry `entry` of list `which`, each with what
    /// a press that couldn't show it found under its name, and in its
    /// tooltip, which the pointer that pressed opens over the line. Its size
    /// goes, as for a file that isn't shown.
    pub fn sent_rows(&self, which: Which, entry: EntryId, files: &SentFiles, place: &Place) -> Vec<SentRow> {
        let mut rows = rows(files, place);
        for row in &mut rows {
            if let Some(note) = self.sent_at(which, entry, row).and_then(|at| self.sent_notes.of(&at)) {
                row.tip = format!("{}: {note}", row.tip);
                row.description = None;
                row.under = Some(note.to_string());
                row.error = true;
            }
        }
        rows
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
    /// listed once, where it was sent last. None for an agent on a remote.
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

    /// Showing `at` in its folder worked, or `note` says why not: the block
    /// to measure again, and in which list, since the words may take
    /// another height.
    pub fn sent_tried(&mut self, at: SentAt, note: Option<String>) -> Option<(Which, Splice)> {
        let (shown, entry) = (at.shown, at.entry);
        if !self.sent_notes.tried(at, note) {
            return None;
        }
        let which = match shown {
            Shown::Main => Which::Main,
            Shown::Child(_) if shown == self.shown() => Which::Subagent,
            Shown::Child(_) => return None,
        };
        let (block, _) = self.list_of(which).own_block(entry)?;
        Some((which, Splice { range: block..block + 1, count: 1 }))
    }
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

        let gone = || Some("the file is gone".to_string());
        let (which, splice) = zone.model.sent_tried(at(Shown::Main, "/p/a.png"), gone()).expect("the row is drawn again");
        assert_eq!((which, splice.count, splice.range.len()), (Which::Main, 1, 1));
        assert_eq!(zone.model.sent_tried(at(Shown::Main, "/p/a.png"), gone()), None, "the same again changes nothing");
        assert_eq!(said(&zone, &files), [(gone(), true), clean[1].clone()]);
        let row = &zone.model.sent_rows(Which::Main, EntryId(2), &files, &Place::Here)[0];
        assert_eq!((row.description.as_deref(), row.tip.as_str()), (None, "/p/a.png: the file is gone"));
        let other = looked(vec![there("/p/c.png", Some("/p/c.png"), 1), there("/p/b.png", Some("/p/b.png"), 2)]);
        assert_eq!(said(&zone, &other), clean, "another file has its number now");
        assert!(zone.model.sent_tried(at(Shown::Main, "/p/a.png"), None).is_some(), "shown after all");
        assert_eq!(said(&zone, &files), clean);

        let child = Shown::Child(ThreadId(1));
        assert_eq!(zone.model.sent_tried(at(child, "/p/a.png"), gone()), None, "not the conversation shown");
        assert_eq!(said(&zone, &files), clean, "a subagent's entry 2 isn't this one");

        zone.model.sent_tried(at(Shown::Main, "/p/a.png"), gone());
        zone.feed(&[Event::Cleared { through: EntryId(2), listed: false }]);
        assert_eq!(said(&zone, &files), clean, "a cleared conversation's");
        zone.model.sent_tried(at(Shown::Main, "/p/a.png"), gone());
        zone.replay(&[added(1, user("go")), entry()]);
        assert_eq!(said(&zone, &files), clean, "a new session's log");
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
