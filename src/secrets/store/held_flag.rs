//! The saved "holds a Brindle secret" flag (OpenSpec change
//! `secrets-unlock-on-request`, review S5): one bool, what the last
//! listing of an open store found, with no name and no value. Where
//! listing a locked store could prompt (Linux, whose provider may answer
//! `SearchItems` with its own unlock dialog), a look at a locked store
//! reads this instead of searching it ([`crate::secrets::lock::held_of`]).
//!
//! It is kept in Brindle's state directory, beside the session file, as
//! [`FILE_NAME`], and written through the state files' own private,
//! atomic writer, which main hands in. Reads and writes block: they run on
//! the background executor or in the CLI's process, never on the UI thread
//! (`process R13`).

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

/// The flag's file in the state directory.
pub const FILE_NAME: &str = "secrets-held";

/// The stand-in's flag file: a test store never writes the real one.
pub const STAND_IN_FILE_NAME: &str = "secrets-held.stand-in";

/// What writes the file's whole text, in one step.
type Writer = dyn Fn(&str) -> io::Result<()> + Send + Sync;

/// Where the flag is kept. Cheap to clone.
#[derive(Clone)]
pub struct HeldFlag(Arc<Kept>);

enum Kept {
    /// The state directory's file, read at `path` and written by `write`.
    File { path: PathBuf, write: Box<Writer> },
    /// Memory only: a run with no state directory, and unit tests.
    Memory(Mutex<Option<bool>>),
}

impl HeldFlag {
    /// The flag in the file at `path`, which `write` replaces.
    pub fn file(path: PathBuf, write: impl Fn(&str) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self(Arc::new(Kept::File { path, write: Box::new(write) }))
    }

    /// A flag kept in memory, starting as `saved`.
    pub fn memory(saved: Option<bool>) -> Self {
        Self(Arc::new(Kept::Memory(Mutex::new(saved))))
    }

    /// The saved flag: `None` when none was saved, or the file can't be
    /// read or isn't one.
    pub fn load(&self) -> Option<bool> {
        match &*self.0 {
            Kept::File { path, .. } => match std::fs::read_to_string(path) {
                Ok(text) => parse(&text),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    log::debug!("reading {}: {error}", path.display());
                    None
                }
            },
            Kept::Memory(saved) => *saved.lock(),
        }
    }

    /// Saves `holds`, what a listing of the open store found. The file is
    /// written only when it changes; a failed write is logged, and the
    /// next listing tries again.
    pub fn save(&self, holds: bool) {
        match &*self.0 {
            Kept::File { path, write } => {
                if self.load() == Some(holds) {
                    return;
                }
                if let Err(error) = write(text(holds)) {
                    log::warn!("writing {}: {error}", path.display());
                }
            }
            Kept::Memory(saved) => *saved.lock() = Some(holds),
        }
    }
}

/// The flag `text` writes, or `None` when it writes none.
pub fn parse(text: &str) -> Option<bool> {
    match text.trim() {
        "secrets" => Some(true),
        "none" => Some(false),
        _ => None,
    }
}

/// The file's text for `holds`.
pub fn text(holds: bool) -> &'static str {
    if holds { "secrets\n" } else { "none\n" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn the_text_says_only_whether_a_secret_is_held() {
        assert_eq!(parse(text(true)), Some(true));
        assert_eq!(parse(text(false)), Some(false));
        assert_eq!(parse(""), None);
        assert_eq!(parse("openai"), None);
    }

    /// The file: none before the first save, written only on a change,
    /// and read back as saved.
    #[test]
    fn the_file_is_written_only_when_the_flag_changes() {
        let dir = TempDir::new("secrets-held-flag");
        let path = dir.join(FILE_NAME);
        let writes = Arc::new(Mutex::new(0));
        let flag = {
            let (path, writes) = (path.clone(), writes.clone());
            HeldFlag::file(path.clone(), move |text| {
                *writes.lock() += 1;
                std::fs::write(&path, text)
            })
        };
        assert_eq!(flag.load(), None);
        flag.save(true);
        flag.save(true);
        assert_eq!((flag.load(), *writes.lock()), (Some(true), 1));
        flag.save(false);
        assert_eq!((flag.load(), *writes.lock()), (Some(false), 2));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "none\n");
        std::fs::write(&path, "garbled").unwrap();
        assert_eq!(flag.load(), None, "a file that isn't one is no flag");
    }

    #[test]
    fn a_memory_flag_keeps_what_was_saved() {
        let flag = HeldFlag::memory(None);
        assert_eq!(flag.load(), None);
        flag.save(false);
        assert_eq!(flag.clone().load(), Some(false));
    }
}
