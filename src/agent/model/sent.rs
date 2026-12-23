//! The rows of a sent-files entry (OpenSpec change `agents-mcp-server`,
//! decision 14): what the zone shows of the files an agent sent, and what a
//! press does. GPUI-free (`fcis R1`): the entry and where its agent runs in,
//! the rows out.
//!
//! Everything here is an agent's text, made safe when the entry was made
//! (`brindle_transcript::sent`): a name, a path and a caption never hide or
//! reorder anything. This module only chooses words, so the heading, a row's
//! description, the plain text and the dump's lines say one thing.

use brindle_term_core::shell_integration::PathStyle;

use crate::agent::transcript::{SentFiles, SentState};
use crate::directory_palette;

/// The most of a remote's path a row's description shows, in characters:
/// the end of it, since a name and its folder say most. The tooltip and the
/// accessible text hold it whole.
const SHOWN_PATH: usize = 36;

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
    /// What follows the name: its size (and, on a remote, where it is), or
    /// why it isn't shown.
    pub description: String,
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
                description: LOOKING.to_string(),
                error: false,
                show: None,
                tip: tip(place, &file.path),
            })
            .collect(),
        SentFiles::Looked { files } => files
            .iter()
            .enumerate()
            .map(|(index, file)| match &file.state {
                SentState::There { original } => {
                    // The real path is the file's, once links are followed;
                    // the agent's own is what it said.
                    let at = original.path.as_deref().unwrap_or(&file.path);
                    let size = crate::agent::model::size(original.bytes);
                    match place {
                        Place::Here => SentRow {
                            index,
                            name: file.name.clone(),
                            description: size,
                            error: false,
                            show: original.path.clone(),
                            tip: at.to_string(),
                        },
                        Place::Remote { host, home, style } => SentRow {
                            index,
                            name: file.name.clone(),
                            description: format!("{size} \u{b7} {host}:{}", cut(&directory_palette::shown(at, home.as_deref(), *style))),
                            error: false,
                            show: None,
                            tip: tip(place, at),
                        },
                    }
                }
                SentState::NotShown { why } => SentRow {
                    index,
                    name: file.name.clone(),
                    description: why.words().to_string(),
                    error: true,
                    show: None,
                    tip: tip(place, &file.path),
                },
            })
            .collect(),
    }
}

/// The whole entry as plain text: the heading, the caption, and a line for
/// each file with its description, as the rows say them, which a test reads
/// the entry as. The rows' own words are the accessible text (each
/// attachment's name and description), so there is one set of words.
#[cfg(test)]
pub fn plain_text(caption: Option<&str>, files: &SentFiles, place: &Place) -> String {
    let mut out = heading(files);
    if let Some(caption) = caption {
        out.push('\n');
        out.push_str(caption);
    }
    for row in rows(files, place) {
        out.push_str(&format!("\n{} ({})", row.name, row.description));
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

/// `path` cut to its last [`SHOWN_PATH`] characters, at a separator when one
/// is near, with `…` in place of the start.
fn cut(path: &str) -> String {
    let count = path.chars().count();
    if count <= SHOWN_PATH {
        return path.to_string();
    }
    let tail: String = path.chars().skip(count - (SHOWN_PATH - 1)).collect();
    let tail = match tail.find('/') {
        Some(at) if at < 12 => &tail[at..],
        Some(_) | None => &tail,
    };
    format!("\u{2026}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{NotShown, Original, SentFile, SentPath};

    fn there(path: &str, real: Option<&str>, bytes: u64) -> SentFile {
        SentFile::new(
            SentPath::new(path),
            SentState::There { original: Original { path: real.map(str::to_string), bytes, modified: None } },
        )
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
        assert_eq!((rows[0].name.as_str(), rows[0].description.as_str()), ("r.pdf", "2 KiB"));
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
        assert_eq!(rows[0].description, "10 bytes");
        assert_eq!(rows[0].tip, "/p/a.png");
    }

    /// A file that couldn't be shown says why, in the error state, and has
    /// no press, each reason in its own words.
    #[test]
    fn a_file_that_isnt_shown_says_why_and_has_no_press() {
        for why in NotShown::ALL {
            let file = SentFile::new(SentPath::new("/p/gone.png"), SentState::NotShown { why });
            let rows = rows(&looked(vec![file]), &Place::Here);
            assert_eq!((rows[0].description.as_str(), rows[0].error, rows[0].show.clone()), (why.words(), true, None), "{why:?}");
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
        assert_eq!(rows[0].description, "2 KiB \u{b7} A8:~/out/report.pdf");
        assert_eq!(rows[0].show, None, "its folder isn't on this computer");
        assert_eq!(rows[0].tip, "A8:~/out/report.pdf");
        // Before its home is known, the path as it is.
        let rows = super::rows(&files, &remote(None));
        assert_eq!(rows[0].description, "2 KiB \u{b7} A8:/home/u/out/report.pdf");
    }

    #[test]
    fn a_long_path_on_a_remote_keeps_its_end_in_the_description_and_all_in_the_tip() {
        let long = format!("/home/u/{}/deeper/still/report.pdf", "folder".repeat(12));
        let files = looked(vec![there(&long, Some(&long), 1)]);
        let rows = rows(&files, &remote(Some("/home/u")));
        let shown = rows[0].description.strip_prefix("1 bytes \u{b7} A8:").expect("the host");
        assert!(shown.starts_with('\u{2026}') && shown.ends_with("/still/report.pdf") && shown.chars().count() <= SHOWN_PATH, "{shown}");
        assert!(rows[0].tip.ends_with("/deeper/still/report.pdf") && rows[0].tip.starts_with("A8:~/folder"), "{}", rows[0].tip);
    }

    /// Files still being looked at show by their names alone, with no press.
    #[test]
    fn files_still_looked_at_show_their_names() {
        let files = SentFiles::Looking { files: SentPath::all(&["/p/a.png", "/p/b.png"]).unwrap() };
        let rows = rows(&files, &Place::Here);
        assert_eq!(rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["a.png", "b.png"]);
        assert!(rows.iter().all(|row| row.description == LOOKING && row.show.is_none() && !row.error));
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
