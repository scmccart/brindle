//! The forward read of an agent's own log, shared by Copilot's event log
//! and Claude's transcript (OpenSpec change `agents-usage-ledger`, design
//! decision 7; moved out of `copilot.rs`, where `agents-usage-copilot`
//! made it, with no change to how Copilot's log is read).
//!
//! A [`Cursor`] says where the last read of a log stopped: its path, how
//! many bytes were fed, and the [`Scan`] they were fed to. The core keeps
//! it in memory, so a new core reads from the start; a read goes on from
//! it while the file is the same and hasn't shrunk ([`Cursor::start`]),
//! and says how it ended ([`Cursor::ending`]). [`Lines`] splits the bytes
//! into complete lines, in pieces of any size, passing over a line past
//! its bound without buffering it.

use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{Map, Value};

/// The most one read takes of a log; a read that stops short of the end it
/// saw is behind, and the next one goes on from where it stopped.
pub const MAX_READ: u64 = 64 * 1024 * 1024;

/// How much a read takes of the file at a time.
pub const CHUNK: usize = 1024 * 1024;

/// What a forward read feeds a log's bytes to: a source's scanner, which
/// keeps the sums of the records it has seen.
pub trait Scan: Default {
    /// Feeds the next bytes of the log.
    fn feed(&mut self, bytes: &[u8]);
    /// How many records the bytes fed so far held.
    fn records(&self) -> u64;
    /// What the conversation keeps of the sums, under the source's key.
    fn entry(&self) -> Map<String, Value>;
}

/// Where the last read of a session's log stopped: its path, how many
/// bytes were fed, and the scanner they were fed to. Kept by the core in
/// memory, so a new core reads from the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor<S> {
    pub path: PathBuf,
    pub offset: u64,
    pub scanner: S,
}

/// Where a read begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Where the last one stopped.
    From(u64),
    /// From the start, with nothing summed.
    Over,
}

impl<S: Scan> Cursor<S> {
    /// A cursor at the start of the log at `path`.
    pub fn new(path: PathBuf) -> Self {
        Cursor {
            path,
            offset: 0,
            scanner: S::default(),
        }
    }

    /// Where a read of the log at `path`, now `len` bytes long, begins:
    /// where this one stopped when it is the same path and the file hasn't
    /// shrunk, else over (another file, or one replaced or truncated).
    pub fn start(&self, path: &Path, len: u64) -> Start {
        if self.path == path && len >= self.offset { Start::From(self.offset) } else { Start::Over }
    }

    /// The cursor a read of the log at `path`, `len` bytes long, goes on
    /// from: `kept` when [`Cursor::start`] says so, else a new one.
    pub fn resume(kept: Option<Self>, path: &Path, len: u64) -> Self {
        match kept {
            Some(kept) if kept.start(path, len) != Start::Over => kept,
            Some(_) | None => Cursor::new(path.to_path_buf()),
        }
    }

    /// Feeds `bytes`, the next ones after [`Cursor::offset`].
    pub fn feed(&mut self, bytes: &[u8]) {
        self.scanner.feed(bytes);
        self.offset = self.offset.saturating_add(bytes.len() as u64);
    }

    /// How a read that began at `from`, of a log `len` bytes long when
    /// opened, ended with this cursor. `gave_out` says a read returned
    /// nothing before `len`: that is the end of what can be read (a file
    /// that shrank, or one that reports more than it holds, such as a
    /// link to a sysfs or FUSE file), not a bound. Behind only when the
    /// read stopped short of `len` at a bound ([`MAX_READ`] or the time)
    /// and moved forward, so a read that goes on as the session's next
    /// always makes progress (`process R8`).
    pub fn ending(&self, from: u64, len: u64, gave_out: bool) -> Ending {
        if !gave_out && self.offset < len && self.offset > from {
            Ending::Behind
        } else if self.scanner.records() == 0 {
            Ending::NoRecords
        } else {
            Ending::Found
        }
    }
}

/// How a read of a session's log ended ([`Cursor::ending`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Read to its end: the sums are the whole log's.
    Found,
    /// Read to its end, with no record in it.
    NoRecords,
    /// Stopped at a bound, after some progress: the next read goes on.
    Behind,
}

/// A log's bytes as complete lines, fed in pieces of any size: a partial
/// last line waits for the next piece, a line past `max` bytes is passed
/// over and never buffered, and a CR before the line feed is dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lines {
    partial: Vec<u8>,
    skipping: bool,
}

impl Lines {
    /// Feeds `bytes`, calling `line` with each line they complete that is
    /// at most `max` bytes long.
    pub fn feed(&mut self, mut bytes: &[u8], max: usize, mut line: impl FnMut(&[u8])) {
        while !bytes.is_empty() {
            let end = bytes.iter().position(|byte| *byte == b'\n');
            let piece = end.map_or(bytes, |end| &bytes[..end]);
            if !self.skipping {
                if self.partial.len() + piece.len() > max {
                    self.partial.clear();
                    self.skipping = true;
                } else {
                    self.partial.extend_from_slice(piece);
                }
            }
            let Some(end) = end else {
                return;
            };
            if !self.skipping {
                let whole = std::mem::take(&mut self.partial);
                line(whole.strip_suffix(b"\r").unwrap_or(&whole));
            }
            self.skipping = false;
            bytes = &bytes[end + 1..];
        }
    }

    /// The bytes of the line still being written.
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.partial.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scanner that counts the lines that say `record`.
    #[derive(Debug, Clone, Default, PartialEq)]
    struct Count {
        lines: Lines,
        records: u64,
    }

    impl Scan for Count {
        fn feed(&mut self, bytes: &[u8]) {
            let records = &mut self.records;
            self.lines.feed(bytes, 16, |line| {
                if line == b"record" {
                    *records += 1;
                }
            });
        }

        fn records(&self) -> u64 {
            self.records
        }

        fn entry(&self) -> Map<String, Value> {
            Map::from_iter([("records".to_owned(), Value::from(self.records))])
        }
    }

    #[test]
    fn a_cursor_goes_on_over_any_scanner() {
        let path = PathBuf::from("log");
        let mut cursor = Cursor::<Count>::new(path.clone());
        cursor.feed(b"record\nother\nrec");
        assert_eq!((cursor.offset, cursor.scanner.records()), (16, 1));
        assert_eq!(cursor.ending(0, 16, false), Ending::Found);
        assert_eq!(cursor.ending(0, 30, false), Ending::Behind);
        assert_eq!(Cursor::<Count>::new(path.clone()).ending(0, 0, false), Ending::NoRecords);
        cursor.feed(b"ord\n");
        assert_eq!(cursor.scanner.records(), 2);
        assert_eq!(Cursor::resume(Some(cursor.clone()), &path, 20), cursor);
        assert_eq!(Cursor::resume(Some(cursor.clone()), &path, 19), Cursor::new(path.clone()));
        assert_eq!(cursor.scanner.entry()["records"], 2);
    }

    #[test]
    fn lines_pass_over_a_long_one_without_buffering_it() {
        let mut lines = Lines::default();
        let mut seen = Vec::new();
        let bytes = format!("short\r\n{}\nnext\n", "x".repeat(100));
        for byte in bytes.as_bytes() {
            lines.feed(std::slice::from_ref(byte), 16, |line| seen.push(line.to_vec()));
            assert!(lines.pending() <= 16);
        }
        assert_eq!(seen, [b"short".to_vec(), b"next".to_vec()]);
        // A line of exactly the bound is kept.
        let mut seen = Vec::new();
        Lines::default().feed(format!("{}\n", "y".repeat(16)).as_bytes(), 16, |line| seen.push(line.len()));
        assert_eq!(seen, [16]);
    }
}
