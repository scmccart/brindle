//! Files an agent sent to the user (OpenSpec change `agents-mcp-server`,
//! design decision 9): what an [`Entry::Sent`](crate::Entry::Sent) holds,
//! and its bounds. Never a file's bytes, and never the tool that sent them.
//!
//! The names, paths and captions are an agent's, so none of them can
//! mislead: a control character, a line separator, or a character that
//! turns or hides text is U+FFFD in each ([`SentPath::new`],
//! [`sent_caption`]). A path that holds one is never looked at
//! ([`plain_path`]), so the path of a file that is there is exactly what
//! the agent gave.

use serde::{Deserialize, Serialize};

use crate::{MAX_PATH, clean};

/// The most files one entry lists; the tool refuses a call with more.
pub const MAX_SENT_FILES: usize = 20;

/// The most a caption keeps, in bytes, cut at a character boundary.
pub const MAX_SENT_CAPTION: usize = 4 * 1024;

/// The most a sent file's name keeps, in bytes: its start and its
/// extension, with `…` between them.
pub const MAX_SENT_NAME: usize = 256;

/// The longest extension a cut name keeps, its dot included.
const MAX_EXTENSION: usize = 32;

/// The files of one send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SentFiles {
    /// A replayed call's files, not looked at yet: the work still to do, so
    /// a new core looks at them with no other record.
    /// [`Event::SentLooked`](crate::Event::SentLooked) completes them.
    Looking { files: Vec<SentPath> },
    /// Each file as it was when it was looked at, in the order sent.
    Looked { files: Vec<SentFile> },
}

impl SentFiles {
    /// How many files the entry lists.
    pub fn len(&self) -> usize {
        match self {
            Self::Looking { files } => files.len(),
            Self::Looked { files } => files.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether `looked` is what became of these files: they are still
    /// looked at, and it holds the same ones in the same order.
    pub(crate) fn completed_by(&self, looked: &[SentFile]) -> bool {
        match self {
            Self::Looking { files } => {
                files.len() == looked.len()
                    && files.iter().zip(looked).all(|(file, looked)| file.name == looked.name && file.path == looked.path)
            }
            Self::Looked { .. } => false,
        }
    }
}

/// A file as the agent named it: `path` is what it gave, and `name` its
/// last component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentPath {
    pub name: String,
    pub path: String,
}

impl SentPath {
    /// `given`, made safe to show and cut at [`MAX_PATH`], with its name.
    /// Only a [`plain_path`] is the same afterwards.
    pub fn new(given: &str) -> Self {
        let mut path = given.chars().map(shown).collect::<String>();
        cut_at(&mut path, MAX_PATH);
        Self { name: file_name(&path), path }
    }

    /// The files `given` names, or `None` when there are none or more than
    /// [`MAX_SENT_FILES`].
    pub fn all<T: AsRef<str>>(given: &[T]) -> Option<Vec<Self>> {
        (1..=MAX_SENT_FILES)
            .contains(&given.len())
            .then(|| given.iter().map(|path| Self::new(path.as_ref())).collect())
    }
}

/// A sent file, looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentFile {
    pub name: String,
    pub path: String,
    #[serde(flatten)]
    pub state: SentState,
}

impl SentFile {
    /// `file`, found to be in `state`.
    pub fn new(file: SentPath, state: SentState) -> Self {
        let SentPath { name, path } = file;
        Self { name, path, state }
    }

    /// Whether the file is there, and so was sent.
    pub fn is_there(&self) -> bool {
        match self.state {
            SentState::There { .. } => true,
            SentState::NotShown { .. } => false,
        }
    }
}

/// What was found of a sent file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SentState {
    There { original: Original },
    NotShown { why: NotShown },
}

/// The file itself, as the server saw it on the handle it opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    /// Where it really is, after links; left out when that path isn't a
    /// [`plain_path`], or isn't text, and the file then can't be shown in
    /// its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub bytes: u64,
    /// When it was last changed, in nanoseconds since 1970; left out when
    /// the system doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
}

/// Why a sent file can't be shown. The person sees which; the agent is
/// told one thing for the first three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotShown {
    /// It isn't there, or its path is empty or longer than [`MAX_PATH`].
    Missing,
    /// A directory, a pipe, a device, or anything else but a file.
    NotAFile,
    Unreadable,
    /// It is on another computer.
    Network,
    /// It wasn't looked at in time.
    TooSlow,
    /// Its path holds a character that an entry would replace, so it wasn't
    /// looked at.
    Hidden,
}

impl NotShown {
    /// Every reason.
    pub const ALL: [Self; 6] =
        [Self::Missing, Self::NotAFile, Self::Unreadable, Self::Network, Self::TooSlow, Self::Hidden];

    /// What a person reads after the file's name.
    pub fn words(self) -> &'static str {
        match self {
            Self::Missing => "not found",
            Self::NotAFile => "not a file",
            Self::Unreadable => "can't be read",
            Self::Network => "on another computer",
            Self::TooSlow => "took too long to look at",
            Self::Hidden => "a hidden character in its path",
        }
    }
}

/// Whether `path` can be looked at ([`path_refusal`]).
pub fn plain_path(path: &str) -> bool {
    path_refusal(path).is_none()
}

/// Why `path` can't be looked at, by its text alone: something in it that
/// an entry would replace, else that it is empty or over [`MAX_PATH`].
pub fn path_refusal(path: &str) -> Option<NotShown> {
    if path.chars().any(misleads) {
        Some(NotShown::Hidden)
    } else if path.is_empty() || path.len() > MAX_PATH {
        Some(NotShown::Missing)
    } else {
        None
    }
}

/// A caption as an entry keeps it: made safe to show, its line breaks kept,
/// cut at [`MAX_SENT_CAPTION`]; none when nothing is left to read.
pub fn sent_caption(given: &str) -> Option<String> {
    let mut caption: String = clean(given.trim()).chars().map(|c| if breaks_lines(c) { c } else { shown(c) }).collect();
    cut_at(&mut caption, MAX_SENT_CAPTION);
    (!caption.is_empty()).then_some(caption)
}

/// The entry as Markdown: the caption as a quotation, then the files as a
/// list, each with its size or why it isn't shown. Every punctuation
/// character of a name or the caption is escaped, so neither can make a
/// link, an image, a heading, code or HTML, or end the list.
pub fn sent_markdown(caption: Option<&str>, files: &SentFiles) -> String {
    let count = files.len();
    let mut out = format!("Sent {count} file{}\n", if count == 1 { "" } else { "s" });
    if let Some(caption) = caption {
        out.push('\n');
        for line in caption.lines() {
            // Leading space would make the line code.
            let line = escaped(line.trim());
            out.push_str(if line.is_empty() { ">" } else { "> " });
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push('\n');
    match files {
        SentFiles::Looking { files } => {
            for file in files {
                out.push_str(&format!("- {}\n", escaped(&file.name)));
            }
        }
        SentFiles::Looked { files } => {
            for file in files {
                let said = match &file.state {
                    SentState::There { original } => format!("{} bytes", original.bytes),
                    SentState::NotShown { why } => why.words().to_owned(),
                };
                out.push_str(&format!("- {} ({said})\n", escaped(&file.name)));
            }
        }
    }
    out
}

/// `text` with a backslash before each ASCII punctuation character, which
/// Markdown then reads as that character and nothing else.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn breaks_lines(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\t')
}

fn shown(c: char) -> char {
    if misleads(c) { '\u{fffd}' } else { c }
}

/// Whether `c` can make one line of text read as another: a control
/// character, a line or paragraph separator, or an invisible one that turns
/// text (the bidirectional marks, embeddings, overrides and isolates) or
/// hides in it, so that two names look the same (the soft hyphen, the
/// grapheme joiner, the Hangul fillers, zero-width spaces, the word joiner
/// and its neighbours, a byte order mark, tags, and the variation selectors
/// past the emoji's). The joiners that Persian, Indic scripts and emoji need
/// stay, and so do the emoji's variation selectors.
fn misleads(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{180e}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}'
        )
}

/// `path`'s last component by either separator, whichever host it is on,
/// and `path` itself when it has none (`/`, `C:\`).
fn file_name(path: &str) -> String {
    let separator = ['/', '\\'];
    let trimmed = path.trim_end_matches(separator);
    let name = trimmed.rsplit(separator).next().filter(|name| !name.is_empty()).unwrap_or(path);
    if name.len() <= MAX_SENT_NAME {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .and_then(|dot| name.get(dot..))
        .filter(|extension| (2..=MAX_EXTENSION).contains(&extension.len()))
        .unwrap_or_default();
    let mut start = name.to_owned();
    cut_at(&mut start, MAX_SENT_NAME - extension.len() - '…'.len_utf8());
    format!("{start}…{extension}")
}

/// `text` cut to at most `limit` bytes at a character boundary.
fn cut_at(text: &mut String, limit: usize) {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(path: &str) -> String {
        SentPath::new(path).name
    }

    #[test]
    fn a_name_is_the_last_component_by_either_separator() {
        for (path, name) in [
            ("/p/a.png", "a.png"),
            ("a.png", "a.png"),
            ("C:\\p\\a.png", "a.png"),
            ("C:/p\\sub/a b.png", "a b.png"),
            ("/p/dir/", "dir"),
            ("/", "/"),
            ("C:\\", "C:"),
            ("~", "~"),
            ("..", ".."),
            ("/p/日本語.png", "日本語.png"),
        ] {
            assert_eq!(named(path), name, "{path}");
            assert_eq!(SentPath::new(path).path, path);
        }
        // Never empty, whatever is given.
        for path in ["", "//", "\\\\", "\n"] {
            assert!(!named(path).is_empty() || path.is_empty(), "{path:?}");
        }
    }

    #[test]
    fn a_character_that_misleads_is_replaced_and_its_path_never_looked_at() {
        for (path, name) in [
            ("/p/invoice\u{202e}fdp.sh", "invoice\u{fffd}fdp.sh"),
            ("/p/a\u{2066}b\u{2069}.png", "a\u{fffd}b\u{fffd}.png"),
            ("/p/a\u{200f}\u{200e}\u{61c}.png", "a\u{fffd}\u{fffd}\u{fffd}.png"),
            ("/p/a\u{1b}[31m.png", "a\u{fffd}[31m.png"),
            ("/p/a\nb.png", "a\u{fffd}b.png"),
            ("/p/a\tb\0c\u{7f}\u{9b}", "a\u{fffd}b\u{fffd}c\u{fffd}\u{fffd}"),
            ("/p/a\u{2028}b\u{2029}c\u{85}", "a\u{fffd}b\u{fffd}c\u{fffd}"),
            ("/p/a\u{200b}\u{feff}\u{2060}.png", "a\u{fffd}\u{fffd}\u{fffd}.png"),
            ("/p/a\u{e0041}.png", "a\u{fffd}.png"),
            // What only makes two names look the same.
            ("/p/a\u{ad}\u{34f}.png", "a\u{fffd}\u{fffd}.png"),
            ("/p/a\u{115f}\u{1160}\u{3164}\u{ffa0}.png", "a\u{fffd}\u{fffd}\u{fffd}\u{fffd}.png"),
            ("/p/a\u{e0100}\u{e01ef}.png", "a\u{fffd}\u{fffd}.png"),
        ] {
            let sent = SentPath::new(path);
            assert_eq!(sent.name, name, "{path:?}");
            assert!(!sent.path.chars().any(misleads));
            assert_eq!(path_refusal(path), Some(NotShown::Hidden), "{path:?}");
        }
        // What other scripts and emoji need stays, and is looked at.
        for path in ["/p/نامه\u{200c}ها.pdf", "/p/👩\u{200d}💻.png", "/p/❤\u{fe0f}.png", "/p/한글.txt", "/p/שלום.txt", "/p/a b's \"c\".png"] {
            assert_eq!(SentPath::new(path).path, path);
            assert!(plain_path(path), "{path:?}");
        }
        assert_eq!(path_refusal(""), Some(NotShown::Missing));
        assert!(plain_path(&"a".repeat(MAX_PATH)));
        assert_eq!(path_refusal(&"a".repeat(MAX_PATH + 1)), Some(NotShown::Missing));
    }

    #[test]
    fn a_long_name_keeps_its_start_and_its_extension_within_the_bound() {
        let name = named(&format!("/p/{}.tar.png", "é".repeat(400)));
        assert!(name.len() <= MAX_SENT_NAME && name.len() > MAX_SENT_NAME - 4, "{}", name.len());
        assert!(name.starts_with("éé") && name.ends_with("….png"), "{name}");
        // Neither a leading dot's nor an over-long one is an extension.
        let plain = named(&format!("/p/{}.{}", "a".repeat(300), "b".repeat(300)));
        assert_eq!(plain.len(), MAX_SENT_NAME);
        assert!(plain.ends_with('…'));
        // A real extension can't be hidden behind many spaces.
        let hidden = named(&format!("/p/report.pdf{}.exe", " ".repeat(500)));
        assert!(hidden.starts_with("report.pdf ") && hidden.ends_with("….exe"));
        // A long path is cut, and its name is of what is left.
        let long = SentPath::new(&format!("/{}/a.png", "d".repeat(2 * MAX_PATH)));
        assert_eq!(long.path.len(), MAX_PATH);
        assert!(long.name.len() <= MAX_SENT_NAME);
    }

    #[test]
    fn one_to_twenty_files_are_taken() {
        let given = |count: usize| (0..count).map(|n| format!("/p/{n}.png")).collect::<Vec<_>>();
        assert_eq!(SentPath::all::<String>(&[]), None);
        assert_eq!(SentPath::all(&given(MAX_SENT_FILES + 1)), None);
        for count in [1, MAX_SENT_FILES] {
            let files = SentPath::all(&given(count)).expect("files");
            assert_eq!(files.len(), count);
            assert_eq!(files[count - 1].name, format!("{}.png", count - 1));
        }
    }

    #[test]
    fn a_caption_keeps_its_lines_and_nothing_that_misleads() {
        assert_eq!(sent_caption(" Before\r\nand after\t1 ").as_deref(), Some("Before\r\nand after\t1"));
        assert_eq!(sent_caption("a\u{202e}b\u{1b}]8;;x\u{7}c").as_deref(), Some("a\u{fffd}b\u{fffd}]8;;x\u{fffd}c"));
        for empty in ["", " \n\t "] {
            assert_eq!(sent_caption(empty), None);
        }
        let long = sent_caption(&"é".repeat(MAX_SENT_CAPTION)).expect("a caption");
        assert_eq!(long.len(), MAX_SENT_CAPTION);
    }

    #[test]
    fn markdown_reads_a_name_and_a_caption_as_plain_text() {
        let file = |path: &str, state: SentState| SentFile::new(SentPath::new(path), state);
        let there = SentState::There { original: Original { path: None, bytes: 12, modified: None } };
        let files = SentFiles::Looked {
            files: vec![
                file("/p/[x](http:evil).png", there.clone()),
                file("/p/![x]<img src=y>`*_#.md", SentState::NotShown { why: NotShown::Missing }),
            ],
        };
        let caption = sent_caption("# Title\n    code\n\n- [link](https://e.example) & <b>\n1. one | two").expect("a caption");
        let markdown = sent_markdown(Some(&caption), &files);
        assert_eq!(
            markdown,
            "Sent 2 files\n\n\
             > \\# Title\n> code\n>\n> \\- \\[link\\]\\(https\\:\\/\\/e\\.example\\) \\& \\<b\\>\n> 1\\. one \\| two\n\n\
             - \\[x\\]\\(http\\:evil\\)\\.png (12 bytes)\n\
             - \\!\\[x\\]\\<img src\\=y\\>\\`\\*\\_\\#\\.md (not found)\n"
        );
        // No punctuation of an agent's is left bare.
        let theirs = escaped("[]()<>!*_`#&|~:/.-+=\"'\\{}^$%@,;?");
        assert!(theirs.chars().collect::<Vec<_>>().chunks(2).all(|pair| pair[0] == '\\'));
        let one = SentFiles::Looking { files: vec![SentPath::new("/p/a.png")] };
        assert_eq!(sent_markdown(None, &one), "Sent 1 file\n\n- a\\.png\n");
    }

    #[test]
    fn only_the_same_files_complete_a_look() {
        let paths = SentPath::all(&["/p/a.png", "/p/b.png"]).expect("files");
        let looked = |paths: &[SentPath]| -> Vec<SentFile> {
            paths.iter().map(|path| SentFile::new(path.clone(), SentState::NotShown { why: NotShown::Missing })).collect()
        };
        let looking = SentFiles::Looking { files: paths.clone() };
        assert!(looking.completed_by(&looked(&paths)));
        assert!(!looking.completed_by(&looked(&paths[..1])));
        assert!(!looking.completed_by(&looked(&[paths[1].clone(), paths[0].clone()])));
        assert!(!SentFiles::Looked { files: looked(&paths) }.completed_by(&looked(&paths)));
    }
}
