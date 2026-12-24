//! Downloads of the files an agent sent (OpenSpec change
//! `agents-sent-files`, design decision 8): whether a press shows the
//! original or a download of the server's copy, the name and the folder a
//! download has, and which downloads a sweep removes.
//!
//! A whole pure module (`fcis R1`–`R3`): what was found on the disk in, what
//! to do out. `src/downloads.rs` does it.
//!
//! The name is an agent's, and may come from another machine: what is
//! written here is a name of Brindle's making ([`FileName`]), so it can't
//! lead out of its folder, hide, or stand for a device, on any platform.

use std::collections::BTreeSet;

use crate::agent::transcript::{NotKept, Original, SentCopy, SentFile, SentId, SentState, StoreName, draws_blank};
use crate::downloads::FoundSession;

/// The longest name a download has, in bytes. With the folders above it, a
/// path in a Windows home still fits the 260 characters that Explorer takes.
pub const MAX_NAME: usize = 160;

/// The longest extension a cut name keeps, its dot included.
const MAX_EXTENSION: usize = 32;

/// What all downloads together keep to.
pub const TOTAL: u64 = 1024 * 1024 * 1024;

const DAY: u64 = 24 * 60 * 60;

/// How long a send that was just written is left alone, however full the
/// downloads are: this Brindle, or another, may still be downloading it, and
/// each piece of it renews its time.
pub const FRESH: u64 = 60 * 60;

/// A name that a download can have on every platform: one component, not
/// hidden, no device's, of at most [`MAX_NAME`] bytes, with no character
/// that is hidden or turns text round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileName(String);

impl FileName {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `sent`, a name as an agent gave it, made safe.
    pub fn new(sent: &str) -> Self {
        Self::numbered(sent, 1)
    }

    /// [`FileName::new`], with ` (count)` before the extension from the
    /// second on.
    fn numbered(sent: &str, count: usize) -> Self {
        let last = sent.rsplit(['/', '\\']).next().unwrap_or_default();
        let safe: String = last.chars().map(|c| if takes_space(c) { ' ' } else if refused(c) { '_' } else { c }).collect();
        let trimmed = safe.trim_start_matches(' ').trim_end_matches(['.', ' ']);
        let mut name = match trimmed.chars().next() {
            None => "file".to_string(),
            // Hidden, or read as an option by a program given the name alone.
            Some('.' | '-') => format!("_{}", &trimmed[1..]),
            Some(_) => trimmed.to_string(),
        };
        if is_device(&name) {
            name.insert(0, '_');
        }
        let suffix = if count > 1 { format!(" ({count})") } else { String::new() };
        // The name as it would be written, cut and numbered. Whether it is a
        // file Explorer reads is found out of that and nothing earlier: a
        // cut, the dots and spaces it leaves at an end, and a number all
        // change what a name ends in.
        let written = fit(&name, &suffix, "");
        let written = if opens_remote_looking(&written) { fit(&name, &suffix, SHELL_TAIL) } else { written };
        Self::sealed(written, &suffix)
    }

    /// The only way to make a name: `candidate` as it would be written, kept
    /// if it is [`valid`], else a plain one that is, with `suffix` so that
    /// two of a send stay apart. A name that no rule above should have let
    /// through never comes out of here.
    fn sealed(candidate: String, suffix: &str) -> Self {
        if valid(&candidate) { Self(candidate) } else { Self(format!("file{suffix}")) }
    }
}

/// `name` cut so that it, `suffix` before its extension and `tail` after it
/// are within [`MAX_NAME`]: its stem gives way, never its extension.
fn fit(name: &str, suffix: &str, tail: &str) -> String {
    let (stem, extension) = split(name);
    let room = MAX_NAME.saturating_sub(extension.len() + suffix.len() + tail.len());
    let mut end = stem.len().min(room);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    // A cut may leave a space or a dot at an end that has no extension.
    let stem = stem[..end].trim_end_matches(['.', ' ']);
    format!("{stem}{suffix}{extension}{tail}")
}

/// Whether `name` is one that a download can have, judged as it is: every
/// rule of the type on the value itself, so that none depends on the order
/// the steps that made it went in.
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with(['.', '-', ' '])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || takes_space(c) || refused(c))
        && !is_device(name)
        && !opens_remote_looking(name)
}

/// What a name of [`SHELL_EXTENSIONS`] gets added, on every platform: a text
/// file, which Explorer shows with a plain icon and reads nothing of.
const SHELL_TAIL: &str = ".txt";

/// The extensions of files that Windows' Explorer reads just by showing
/// them, and that can name another computer (an icon at `\\host\share`, a
/// library, a search connector), so that showing the folder can give the
/// user's Windows login to it (OpenSpec change `agents-sent-files`, decision
/// 9). The first nine are the ones the user named; the rest are the other
/// shell objects that Microsoft's documentation lists with them: `.pif` is
/// a shortcut as `.lnk` is (MS10-046), `.shb` and `.shs` are shell scraps,
/// `.xnk` an Exchange shortcut, `.settingcontent-ms` and `.appref-ms` open
/// a setting and a ClickOnce application, `.desklink`, `.mydocs`,
/// `.zfsendtotarget` and `.mapimail` are the shell's own targets as files,
/// `.deskthemepack` is `.themepack` with its pictures inside, and
/// `.appcontent-ms` is on the list that Outlook on the web blocks. Lower case.
const SHELL_EXTENSIONS: [&str; 21] = [
    ".lnk",
    ".url",
    ".scf",
    ".library-ms",
    ".searchconnector-ms",
    ".search-ms",
    ".website",
    ".theme",
    ".themepack",
    ".pif",
    ".shb",
    ".shs",
    ".xnk",
    ".settingcontent-ms",
    ".appref-ms",
    ".desklink",
    ".mydocs",
    ".zfsendtotarget",
    ".mapimail",
    ".deskthemepack",
    ".appcontent-ms",
];

/// Whether `name`, trailing dots and spaces already gone, is of a kind that
/// Explorer reads by showing it: one of [`SHELL_EXTENSIONS`] or
/// `desktop.ini`, whatever the case.
fn opens_remote_looking(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "desktop.ini" || SHELL_EXTENSIONS.iter().any(|extension| lower.ends_with(extension) && lower.len() > extension.len())
}

/// `name`'s stem and its extension with the dot; none when it has no short
/// one.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && (2..=MAX_EXTENSION).contains(&(name.len() - dot)) => name.split_at(dot),
        Some(_) | None => (name, ""),
    }
}

/// Any space but the ordinary one, which a name may look the same with.
fn takes_space(c: char) -> bool {
    c != ' ' && c.is_whitespace() && !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')
}

/// A character that no name here has: what Windows refuses, a control
/// character, one that draws nothing or turns the text round it, and what an
/// entry puts in the place of those.
fn refused(c: char) -> bool {
    c != ' ' && (draws_blank(c) || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\u{fffd}'))
}

/// Whether Windows reads `name` as a device, whatever its extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return true;
    }
    let Some(port) = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")) else { return false };
    let mut digits = port.chars();
    matches!((digits.next(), digits.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
}

/// The names of a send's files, in the order sent: two that would be one
/// file on a disk that ignores case are told apart by a number, worked out
/// from the whole send, so a file always has the same name.
pub fn names<'a>(sent: impl IntoIterator<Item = &'a str>) -> Vec<FileName> {
    let mut taken = BTreeSet::new();
    let name = |sent: &str| {
        (1..).map(|count| FileName::numbered(sent, count)).find(|name| taken.insert(folded(name.as_str()))).unwrap_or_else(|| FileName::new(sent))
    };
    sent.into_iter().map(name).collect()
}

/// `name` as one that ignores case reads it: upper case first, since two
/// letters may share theirs and not their lower case (`σ`, `ς`).
fn folded(name: &str) -> String {
    name.to_uppercase().to_lowercase()
}

/// Where a download is under the downloads' directory: the session's folder,
/// the send's, and its name there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub store: StoreName,
    /// The send's lowest copy, which no other send of the session has.
    pub send: SentId,
    pub name: FileName,
}

/// Where the download of `files[index]` is; none without a copy of it.
pub fn target(files: &[SentFile], index: usize) -> Option<Target> {
    let (store, _) = files.get(index)?.kept()?;
    let send = files.iter().filter_map(SentFile::kept).filter(|(own, _)| *own == store).map(|(_, id)| id).min()?;
    let name = names(files.iter().map(|file| file.name.as_str())).into_iter().nth(index)?;
    Some(Target { store: store.clone(), send, name })
}

/// What is at the original's path now, on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalNow {
    /// A regular file with the length and the time of when it was sent.
    Same,
    /// A regular file, and another by one of them.
    Changed,
    Missing,
    /// Something that isn't shown: a link, a folder, a pipe, a path on
    /// another computer, or a file that can't be looked at.
    Other,
    /// The agent runs on a remote, so its path says nothing here.
    Elsewhere,
}

impl OriginalNow {
    /// A regular file of `bytes`, last changed at `modified` in nanoseconds
    /// since 1970, where `original` was. With no time in the entry, its
    /// length is all there is to go by.
    pub fn of(original: &Original, bytes: u64, modified: Option<i64>) -> Self {
        let time = original.modified.is_none_or(|sent| modified == Some(sent));
        if bytes == original.bytes && time { Self::Same } else { Self::Changed }
    }
}

/// Which file a press shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The original. What isn't shown any more is refused where it is shown
    /// (`links::show_in_folder`), which says why.
    Original,
    /// The original as it is now, since no copy says what it was.
    ChangedOriginal,
    /// The server's copy, downloaded.
    Download,
    /// Neither is there.
    Neither(NotKept),
}

/// Which file a press on one shows, that is `now` at its path and of which
/// the server kept `copy`.
pub fn source(now: OriginalNow, copy: &SentCopy) -> Source {
    match (now, copy) {
        (OriginalNow::Same, _) => Source::Original,
        (_, SentCopy::Kept { .. }) => Source::Download,
        (OriginalNow::Changed, SentCopy::NotKept { .. }) => Source::ChangedOriginal,
        (OriginalNow::Other, SentCopy::NotKept { .. }) => Source::Original,
        (OriginalNow::Missing | OriginalNow::Elsewhere, SentCopy::NotKept { why }) => Source::Neither(*why),
    }
}

/// What a row says of a file that can't be shown for `why`.
pub fn not_kept(why: NotKept) -> &'static str {
    match why {
        NotKept::Gone => "no longer kept",
        NotKept::TooLarge => "no copy of it is kept: it was too large",
        NotKept::NoRoom => "no copy of it is kept: there was no room",
        NotKept::TooSlow => "no copy of it is kept: copying took too long",
        NotKept::Failed => "no copy of it is kept: it couldn't be copied",
    }
}

/// The copy of `file`, if it is there.
pub fn copy_of(file: &SentFile) -> Option<&SentCopy> {
    match &file.state {
        SentState::There { copy, .. } => Some(copy),
        SentState::NotShown { .. } => None,
    }
}

/// What a sweep removes: whole sessions, and sends of others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Swept {
    pub sessions: Vec<String>,
    /// A session's folder, and the send's in it.
    pub sends: Vec<(String, String)>,
}

/// What to remove of `found`, at `now` in seconds since 1970: the sessions
/// of which nothing was written or shown for `keep_days`, a day at least,
/// then the oldest sends until the rest fit [`TOTAL`], none of them
/// [`FRESH`]. A folder whose name isn't one Brindle gives is left.
///
/// A time that is still to come is as good as now: a clock that was set
/// back removes nothing.
pub fn sweep(found: &[FoundSession], keep_days: u32, now: u64) -> Swept {
    let keep = u64::from(keep_days.max(1)) * DAY;
    let mut swept = Swept::default();
    let mut kept = Vec::new();
    for session in found.iter().filter(|session| StoreName::new(&session.name).is_some()) {
        if now.saturating_sub(session.used) > keep {
            swept.sessions.push(session.name.clone());
        } else {
            kept.extend(session.sends.iter().filter(|send| is_send(&send.name)).map(|send| (session, send)));
        }
    }
    let mut total = kept.iter().fold(0u64, |total, (_, send)| total.saturating_add(send.bytes));
    kept.sort_by(|(a, x), (b, y)| (x.written, &a.name, &x.name).cmp(&(y.written, &b.name, &y.name)));
    for (session, send) in kept {
        if total <= TOTAL {
            break;
        }
        if now.saturating_sub(send.written) > FRESH && send.bytes > 0 {
            total -= send.bytes;
            swept.sends.push((session.name.clone(), send.name.clone()));
        }
    }
    swept
}

/// Whether `name` is a send's folder: a number as Brindle writes it.
fn is_send(name: &str) -> bool {
    name.parse::<u64>().is_ok_and(|number| number.to_string() == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::SentPath;
    use crate::downloads::FoundSend;

    fn safe(sent: &str) -> String {
        FileName::new(sent).as_str().to_string()
    }

    /// Every rule of the one table, on every platform.
    #[test]
    fn a_name_is_made_safe_by_one_rule() {
        let table = [
            ("report.pdf", "report.pdf"),
            ("Über uns (2).tar.gz", "Über uns (2).tar.gz"),
            // The last component by either separator.
            ("../../.bashrc", "_bashrc"),
            (r"..\..\evil.png", "evil.png"),
            (r"C:\Windows\x.txt", "x.txt"),
            ("/", "file"),
            ("..", "file"),
            ("", "file"),
            // Streams, and what Windows refuses.
            ("a.txt:Zone.Identifier", "a.txt_Zone.Identifier"),
            ("a<b>c\"d|e?f*g.txt", "a_b_c_d_e_f_g.txt"),
            // Control, hidden, and turning characters.
            ("a\nb\0c\u{1b}[31m.txt", "a_b_c_[31m.txt"),
            ("invoice\u{202e}fdp.sh", "invoice_fdp.sh"),
            ("invoice\u{fffd}fdp.sh", "invoice_fdp.sh"),
            ("a\u{200b}b\u{200d}c\u{feff}.txt", "a_b_c_.txt"),
            ("a\u{e0041}.txt", "a_.txt"),
            ("a\u{a0}b\u{3000}.txt", "a b.txt"),
            // Hidden, or an option.
            (".profile", "_profile"),
            ("-rf", "_rf"),
            ("--help", "_-help"),
            (" .hidden", "_hidden"),
            // What Windows drops at the end.
            ("a.txt. . ", "a.txt"),
            ("a.exe .", "a.exe"),
            ("   ", "file"),
            // Devices, whatever follows the first dot.
            ("con", "_con"),
            ("NUL.txt", "_NUL.txt"),
            ("nul .tar.gz", "_nul .tar.gz"),
            ("Com1.log", "_Com1.log"),
            ("LPT\u{b9}", "_LPT\u{b9}"),
            ("CONIN$", "_CONIN$"),
            ("com10.txt", "com10.txt"),
            ("console.txt", "console.txt"),
            ("COM.txt", "COM.txt"),
        ];
        for (sent, name) in table {
            assert_eq!(safe(sent), name, "{sent:?}");
        }
    }

    /// A file that Explorer reads by showing it, and that can name another
    /// computer, is saved as text, whatever the case and whatever follows
    /// its name that Windows drops, on every platform.
    #[test]
    fn a_file_that_explorer_reads_by_showing_it_is_saved_as_text() {
        let table = [
            ("a.lnk", "a.lnk.txt"),
            ("a.URL", "a.URL.txt"),
            ("a.scf", "a.scf.txt"),
            ("a.library-ms", "a.library-ms.txt"),
            ("a.searchConnector-ms", "a.searchConnector-ms.txt"),
            ("a.search-ms", "a.search-ms.txt"),
            ("a.Website", "a.Website.txt"),
            ("a.theme", "a.theme.txt"),
            ("a.themepack", "a.themepack.txt"),
            ("a.deskthemepack", "a.deskthemepack.txt"),
            ("a.MAPIMail", "a.MAPIMail.txt"),
            ("a.appcontent-ms", "a.appcontent-ms.txt"),
            ("desktop.ini", "desktop.ini.txt"),
            ("Desktop.INI", "Desktop.INI.txt"),
            // What Windows drops from the end is gone first.
            ("a.lnk. . ", "a.lnk.txt"),
            ("a.LNK ", "a.LNK.txt"),
            ("desktop.ini.", "desktop.ini.txt"),
            // Another folder, a stream, or a device in front.
            ("/home/u/a.lnk", "a.lnk.txt"),
            (r"..\..\a.scf", "a.scf.txt"),
            ("a.lnk:Zone.Identifier", "a.lnk_Zone.Identifier"),
            ("nul.lnk", "_nul.lnk.txt"),
            // The rest of the shell's objects that Microsoft lists with them.
            ("a.pif", "a.pif.txt"),
            ("a.settingcontent-ms", "a.settingcontent-ms.txt"),
            ("a.appref-ms", "a.appref-ms.txt"),
            // What is no such file stays as it is.
            ("lnk", "lnk"),
            (".lnk", "_lnk"),
            ("a.lnk.txt", "a.lnk.txt"),
            ("a.lnkx", "a.lnkx"),
            ("a.url.pdf", "a.url.pdf"),
            ("my-desktop.ini.bak", "my-desktop.ini.bak"),
            ("desktop.ini.old", "desktop.ini.old"),
            ("notdesktop.ini", "notdesktop.ini"),
        ];
        for (sent, name) in table {
            assert_eq!(safe(sent), name, "{sent:?}");
        }
    }

    /// The text is within the bound however long the name, and a second name
    /// in a send takes its number before the extension, not after the text.
    #[test]
    fn the_text_a_shell_file_gets_fits_the_bound_and_the_numbers() {
        let long = format!("{}.searchConnector-ms", "é".repeat(200));
        let name = safe(&long);
        assert!(name.len() <= MAX_NAME && name.ends_with(".searchConnector-ms.txt"), "{name}");
        let names = names(["/a/x.lnk", "/b/X.LNK"]);
        assert_eq!((names[0].as_str(), names[1].as_str()), ("x.lnk.txt", "X (2).LNK.txt"));
    }

    /// Whatever the name, it is one plain component within the bound, and
    /// making it safe again changes nothing.
    #[test]
    fn no_name_breaks_the_rules() {
        let parts = [
            "/", "\\", ".", "..", "-", " ", ":", "con", "nul", "a", "é", "\u{1f600}", "\u{202e}", "\0", "\r\n", "*", ".exe", "~", "$", "\u{2028}", "ſ",
        ];
        let long = "é".repeat(200);
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for round in 0..20_000 {
            let mut sent = String::new();
            for _ in 0..(round % 9) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                sent.push_str(match (seed % 23) as usize {
                    at if at < parts.len() => parts[at],
                    _ => &long,
                });
            }
            for name in names([sent.as_str(), sent.as_str()]) {
                let name = name.as_str();
                assert!(!name.is_empty() && name.len() <= MAX_NAME, "{sent:?}: {name:?}");
                assert!(!name.starts_with(['.', '-', ' ']) && !name.ends_with(['.', ' ']), "{sent:?}: {name:?}");
                assert!(!name.chars().any(|c| c.is_control() || refused(c)), "{sent:?}: {name:?}");
                assert!(!is_device(name), "{sent:?}: {name:?}");
                let path = std::path::Path::new(name);
                assert_eq!(path.components().count(), 1, "{sent:?}: {name:?}");
                assert_eq!(path.file_name(), Some(std::ffi::OsStr::new(name)));
                assert_eq!(safe(name), name, "{sent:?}");
            }
        }
    }

    /// The rule for files that Explorer reads is about the name as it is
    /// written, so no cut, no trimming of dots and spaces and no number
    /// changes what it finds: no name has the rule's ending, whatever came
    /// before, after or at the cut.
    #[test]
    fn no_name_written_is_one_that_explorer_reads_by_showing_it() {
        let endings = SHELL_EXTENSIONS
            .iter()
            .flat_map(|extension| [extension.to_string(), extension.to_uppercase(), format!("{}{}", extension[..2].to_uppercase(), &extension[2..])])
            .chain(["searchConnector-ms", "Library-MS"].map(|extension| format!(".{extension}")))
            .chain(["desktop.ini", "Desktop.INI", "DESKTOP.ini"].map(String::from))
            .collect::<Vec<_>>();
        let fillers = [("x", 1), ("é", 2), ("\u{1f600}", 4)];
        let after = ["", " ", ". ", "...", " (10)", ".lnk"];
        let mut checked = 0;
        for ending in &endings {
            for (filler, width) in fillers {
                // The ending's first byte at each place around the cut.
                for before in MAX_NAME - ending.len() - 3..=MAX_NAME + 1 {
                    for padding in [0, 6, 40] {
                        for stuff in after {
                            let head = filler.repeat(before / width);
                            let sent = format!("{head}{ending}{stuff}{}", "y".repeat(padding));
                            let spaced = format!("{head}{ending}{}{}", " ".repeat(padding * 4), if padding % 2 == 0 { "y" } else { "" });
                            for sent in [sent, spaced] {
                                // Eleven of one name make ` (2)` and ` (10)`.
                                let copies = if padding == 0 && stuff.is_empty() { 11 } else { 2 };
                                for name in names(std::iter::repeat_n(sent.as_str(), copies)) {
                                    let name = name.as_str();
                                    checked += 1;
                                    assert!(!opens_remote_looking(name), "{sent:?}: {name:?}");
                                    assert!(!name.is_empty() && name.len() <= MAX_NAME, "{sent:?}: {name:?}");
                                    assert!(!name.ends_with(['.', ' ']), "{sent:?}: {name:?}");
                                    assert!(!is_device(name), "{sent:?}: {name:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000, "{checked}");
    }

    /// A name that is no good as it is made, whatever made it, is replaced
    /// by one that is: a value of the type is always one that is written.
    #[test]
    fn a_value_of_the_type_is_always_valid() {
        for candidate in ["x.lnk", "desktop.ini", "a.lnk ", ".hidden", "con", "", &"x".repeat(MAX_NAME + 1)] {
            let name = FileName::sealed(candidate.to_string(), "");
            assert!(valid(name.as_str()), "{candidate:?}: {name:?}");
        }
        assert_eq!(FileName::sealed("x.lnk".into(), " (2)").as_str(), "file (2)");
        assert_eq!(FileName::sealed("fine.txt".into(), "").as_str(), "fine.txt");
    }

    #[test]
    fn a_long_name_keeps_its_extension() {
        let name = safe(&format!("{}.tar.gz", "é".repeat(300)));
        assert_eq!(name.len(), MAX_NAME - 1, "an é doesn't fit the last byte");
        assert!(name.starts_with('é') && name.ends_with("é.gz"));
        assert_eq!(safe(&"x".repeat(300)).len(), MAX_NAME);
        // An extension that is no extension is cut with the rest.
        assert_eq!(safe(&format!("a.{}", "x".repeat(300))).len(), MAX_NAME);
        // A cut that ends at a space or a dot.
        assert_eq!(safe(&format!("{} b", "x".repeat(MAX_NAME - 1))), "x".repeat(MAX_NAME - 1));
        let two = names([format!("{}.png", "y".repeat(300)).as_str(); 2]);
        assert!(two[1].as_str().ends_with("y (2).png") && two[1].as_str().len() == MAX_NAME);
    }

    /// Two names of one send never meet, on a disk that ignores case either,
    /// and a file's name doesn't depend on which was pressed first.
    #[test]
    fn names_of_one_send_are_told_apart() {
        let named = |sent: &[&str]| names(sent.iter().copied()).into_iter().map(|name| name.0).collect::<Vec<_>>();
        assert_eq!(named(&["log.txt", "log.txt", "log.txt"]), ["log.txt", "log (2).txt", "log (3).txt"]);
        assert_eq!(named(&["Report.PDF", "report.pdf"]), ["Report.PDF", "report (2).pdf"]);
        assert_eq!(named(&["a (2).txt", "a.txt", "A.txt"]), ["a (2).txt", "a.txt", "A (3).txt"]);
        assert_eq!(named(&["σ.txt", "ς.txt"]), ["σ.txt", "ς (2).txt"]);
        // Made the same by the rule itself.
        assert_eq!(named(&["a:b", "a?b", ".x", "-x"]), ["a_b", "a_b (2)", "_x", "_x (2)"]);
        assert_eq!(named(&["con", "_con"]), ["_con", "_con (2)"]);
    }

    fn store(last: char) -> StoreName {
        StoreName::new(&format!("20261223-000000000000000{last}")).expect("a store's name")
    }

    fn file(path: &str, copy: SentCopy) -> SentFile {
        let original = Original { path: Some(path.into()), bytes: 1, modified: None };
        SentFile::new(SentPath::new(path), SentState::There { original, copy })
    }

    fn kept(id: u64) -> SentCopy {
        SentCopy::Kept { store: store('1'), id: SentId(id), picture: None }
    }

    /// The folder is the send's, whichever file is pressed, and a file
    /// without a copy still takes its name.
    #[test]
    fn a_download_is_in_its_sends_folder_under_its_own_name() {
        let gone = SentCopy::NotKept { why: NotKept::NoRoom };
        let files = [file("/a/log.txt", gone), file("/b/log.txt", kept(8)), file("/c/x.csv", kept(7))];
        assert_eq!(target(&files, 0), None);
        let second = target(&files, 1).expect("it has a copy");
        assert_eq!((second.store.clone(), second.send, second.name.as_str()), (store('1'), SentId(7), "log (2).txt"));
        assert_eq!(target(&files, 2).map(|target| target.send), Some(SentId(7)));
        assert_eq!(target(&files, 3), None);
    }

    /// Its length and its time say whether an original is as it was sent.
    #[test]
    fn an_original_with_another_length_or_time_has_changed() {
        let timed = Original { path: Some("/p/a".into()), bytes: 10, modified: Some(100) };
        let untimed = Original { modified: None, ..timed.clone() };
        assert_eq!(OriginalNow::of(&timed, 10, Some(100)), OriginalNow::Same);
        for (bytes, modified) in [(11, Some(100)), (10, Some(101)), (10, None)] {
            assert_eq!(OriginalNow::of(&timed, bytes, modified), OriginalNow::Changed, "{bytes} {modified:?}");
        }
        assert_eq!(OriginalNow::of(&untimed, 10, Some(5)), OriginalNow::Same);
        assert_eq!(OriginalNow::of(&untimed, 9, Some(5)), OriginalNow::Changed);
    }

    /// The spec's "The original, or a download of what was sent".
    #[test]
    fn the_original_is_shown_only_while_it_is_what_was_sent() {
        let gone = SentCopy::default();
        let large = SentCopy::NotKept { why: NotKept::TooLarge };
        let table = [
            (OriginalNow::Same, &kept(1), Source::Original),
            (OriginalNow::Same, &large, Source::Original),
            (OriginalNow::Changed, &kept(1), Source::Download),
            (OriginalNow::Changed, &large, Source::ChangedOriginal),
            (OriginalNow::Missing, &kept(1), Source::Download),
            (OriginalNow::Missing, &gone, Source::Neither(NotKept::Gone)),
            (OriginalNow::Other, &kept(1), Source::Download),
            (OriginalNow::Other, &gone, Source::Original),
            (OriginalNow::Elsewhere, &kept(1), Source::Download),
            (OriginalNow::Elsewhere, &large, Source::Neither(NotKept::TooLarge)),
        ];
        for (now, copy, expected) in table {
            assert_eq!(source(now, copy), expected, "{now:?} {copy:?}");
        }
        for why in NotKept::ALL {
            assert!(not_kept(why).contains("kept"), "{why:?}");
        }
    }

    const NOW: u64 = 1_800_000_000;

    fn send(name: &str, bytes: u64, written: u64) -> FoundSend {
        FoundSend { name: name.into(), bytes, written }
    }

    fn session(last: char, used: u64, sends: Vec<FoundSend>) -> FoundSession {
        FoundSession { name: store(last).as_str().into(), used, sends }
    }

    fn name(last: char) -> String {
        store(last).as_str().into()
    }

    /// The spec's "Old downloads" and "Keeping nothing".
    #[test]
    fn a_session_goes_once_it_wasnt_used_for_the_keep_time() {
        let found = [session('1', NOW - 15 * DAY, vec![]), session('2', NOW - 14 * DAY, vec![]), session('3', NOW - 3600, vec![])];
        assert_eq!(sweep(&found, 14, NOW), Swept { sessions: vec![name('1')], sends: vec![] });
        assert_eq!(sweep(&found, 0, NOW).sessions, [name('1'), name('2')], "an hour ago isn't a day");
        assert_eq!(sweep(&found, 1, NOW).sessions, sweep(&found, 0, NOW).sessions);
        assert_eq!(sweep(&found, u32::MAX, NOW), Swept::default());
        // A clock that was set back, and a file from the future.
        assert_eq!(sweep(&found, 0, 0), Swept::default());
    }

    /// The oldest sends go first, whichever session has them, until the rest
    /// fit; one that was just written stays, however full it is.
    #[test]
    fn the_oldest_sends_go_until_the_rest_fit() {
        let half = TOTAL / 2;
        let old = |days: u64| NOW - days * DAY;
        let found = [
            session('1', NOW, vec![send("1", half, old(3)), send("9", half, old(1))]),
            session('2', NOW, vec![send("1", half, old(2)), send("4", 0, old(9))]),
        ];
        assert_eq!(sweep(&found, 14, NOW).sends, [(name('1'), "1".to_string())]);
        // Exactly the bound fits.
        assert_eq!(sweep(&found[..1], 14, NOW), Swept::default());
        // Ones that are being downloaded, or were a moment ago.
        let fresh = [session('1', NOW, vec![send("1", TOTAL, NOW - 60), send("2", TOTAL, NOW + 60), send("3", 5, old(1))])];
        assert_eq!(sweep(&fresh, 14, NOW).sends, [(name('1'), "3".to_string())]);
        // A session that goes takes its bytes with it.
        let gone = [session('1', old(20), vec![send("1", TOTAL, old(20))]), session('2', NOW, vec![send("2", TOTAL, old(1))])];
        assert_eq!(sweep(&gone, 14, NOW), Swept { sessions: vec![name('1')], sends: vec![] });
        let huge = [session('1', NOW, vec![send("1", u64::MAX, old(2)), send("2", u64::MAX, old(1))])];
        assert!(!sweep(&huge, 14, NOW).sends.is_empty());
    }

    /// Only what has a name of Brindle's is ever named to be removed.
    #[test]
    fn a_folder_with_another_name_is_left() {
        let odd = |name: &str| FoundSession { name: name.into(), used: 0, sends: vec![send("1", TOTAL * 2, 0)] };
        let found = ["photos", "..", "", "20261223-000000000000000G", "20261223-0000000000000001x"].map(odd);
        assert_eq!(sweep(&found, 0, NOW), Swept::default());
        let sends = ["mine", "01", "+1", "1.bak", "-1"].map(|name| send(name, TOTAL * 2, NOW - DAY));
        assert_eq!(sweep(&[session('1', NOW, sends.to_vec())], 0, NOW), Swept::default());
    }
}
