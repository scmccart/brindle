//! What the program that makes a small picture came to (OpenSpec change
//! `agents-small-thumbnails`, design decisions 1 to 3): how it says how it
//! ended, how long and how much it may answer, and what the core makes of
//! that. The image it decoded may have taken it over, so its answer is
//! believed no further than it can be checked: it is a PNG, no larger than
//! was asked for.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`). The program is
//! `server/picture.rs`, and each platform's `small_picture` runs it.

use std::time::Duration;

use brindle_transcript::{ImageType, image_size, image_type};

use crate::program::RunOutcome;

/// How long one picture is worked on.
pub const TIME: Duration = Duration::from_secs(10);

/// The most of the program's answer that is read, for a picture within
/// `edge`: more than a PNG of its pixels ever takes.
pub fn most(edge: u32) -> usize {
    let edge = edge as usize;
    edge.saturating_mul(edge).saturating_mul(4).saturating_add(64 * 1024)
}

/// What asking for a small picture came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Small {
    /// Its PNG.
    Picture(Vec<u8>),
    /// The image can't be drawn, whoever tries.
    Undrawable,
    /// It couldn't be tried.
    Unavailable(Why),
    /// The copy isn't kept any more.
    Gone,
}

/// Why a small picture couldn't be tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// This time.
    Now(String),
    /// Nor will another be: this host doesn't make them.
    Ever(String),
}

/// How the program ended, as its exit status. Each is apart from a panic's
/// 101 and the helper's own 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The whole PNG was written.
    Drawn,
    /// The image can't be drawn.
    Undrawable,
    /// It couldn't shut itself in, and has read nothing.
    CantShutIn,
}

impl Status {
    const ALL: [Self; 3] = [Self::Drawn, Self::Undrawable, Self::CantShutIn];

    pub const fn code(self) -> i32 {
        match self {
            Self::Drawn => 0,
            Self::Undrawable => 10,
            Self::CantShutIn => 11,
        }
    }

    fn of(code: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.code() == code)
    }
}

/// What the core itself sees of the image once the program ended: whether any
/// of it was read. The two share the place in the file up to which it is, and
/// a program that is shut in can't put that back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Untouched,
    Read,
}

/// What a run of the program for a picture within `edge` came to. One that
/// crashed or took too long has an image that can't be drawn. One that
/// something else killed doesn't: the kernel picks it first when memory runs
/// out.
///
/// That a host makes no small pictures holds for the core's life, so it is
/// believed only while the image was `Untouched`: until then the program is
/// Brindle's own, whatever the image holds.
pub fn verdict(ran: RunOutcome, edge: u32, image: Input) -> Small {
    let (code, stdout, stderr, truncated) = match ran {
        RunOutcome::Exited { code, stdout, stderr, truncated } => (code, stdout, stderr, truncated),
        RunOutcome::TimedOut => return Small::Undrawable,
        RunOutcome::Killed => return Small::Unavailable(Why::Now("something killed the program that makes it".into())),
        RunOutcome::NotFound => return Small::Unavailable(Why::Now("the helper's own program isn't there".into())),
        RunOutcome::Failed(why) => return Small::Unavailable(Why::Now(why)),
    };
    let Some(code) = code else { return Small::Undrawable };
    match (Status::of(code), image) {
        (Some(Status::Drawn), _) if !truncated && is_small(&stdout, edge) => Small::Picture(stdout),
        (Some(Status::CantShutIn), Input::Untouched) => Small::Unavailable(Why::Ever(printable(&stderr))),
        (Some(Status::Drawn | Status::Undrawable), _) | (Some(Status::CantShutIn), Input::Read) => Small::Undrawable,
        // It never got so far as to read the image.
        (None, _) => Small::Unavailable(Why::Now(format!("the program that makes it ended with {code}"))),
    }
}

/// The first 200 characters of what a program said, for a line of the log:
/// anything but plain ones is written out.
fn printable(said: &[u8]) -> String {
    let plain = |said: char| said == ' ' || said.is_ascii_graphic();
    let shown = |said: char| if plain(said) { said.to_string() } else { said.escape_default().to_string() };
    String::from_utf8_lossy(said).trim().chars().take(200).map(shown).collect()
}

/// Whether `answer` is a PNG with no edge over `edge`.
fn is_small(answer: &[u8], edge: u32) -> bool {
    image_type(answer) == Some(ImageType::Png) && image_size(answer).is_some_and(|(width, height)| width <= edge && height <= edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    fn exited(code: Option<i32>, stdout: Vec<u8>) -> RunOutcome {
        RunOutcome::Exited { code, stdout, stderr: b"no filter\n".to_vec(), truncated: false }
    }

    /// Of a program that has read some of its image.
    fn verdict_of(ran: RunOutcome) -> Small {
        verdict(ran, 264, Input::Read)
    }

    #[test]
    fn an_answer_is_a_picture_only_when_it_is_a_png_of_the_size() {
        for (width, height) in [(264, 264), (1, 1), (264, 1)] {
            assert_eq!(verdict_of(exited(Some(0), png(width, height))), Small::Picture(png(width, height)));
        }
        let gif = b"GIF89a\x01\0\x01\0".to_vec();
        for wrong in [png(265, 1), png(1, 265), png(0, 0), png(4000, 4000), png(264, 264)[..20].to_vec(), gif, Vec::new()] {
            assert_eq!(verdict_of(exited(Some(0), wrong)), Small::Undrawable);
        }
        let RunOutcome::Exited { code, stdout, stderr, .. } = exited(Some(0), png(1, 1)) else { unreachable!() };
        assert_eq!(verdict_of(RunOutcome::Exited { code, stdout, stderr, truncated: true }), Small::Undrawable, "more than it may say");
    }

    /// What the image did to it is the image's fault; what kept it from
    /// starting, or ended it from outside, isn't.
    #[test]
    fn a_program_that_failed_says_whose_fault_it_was() {
        for input in [Input::Untouched, Input::Read] {
            assert_eq!(verdict(exited(Some(10), png(1, 1)), 264, input), Small::Undrawable);
            assert_eq!(verdict(exited(None, png(1, 1)), 264, input), Small::Undrawable, "crashed");
            assert_eq!(verdict(RunOutcome::TimedOut, 264, input), Small::Undrawable);
            assert!(matches!(verdict(RunOutcome::Killed, 264, input), Small::Unavailable(Why::Now(_))), "out of memory, say");
            for odd in [1, 2, 101, 127, -1] {
                assert!(matches!(verdict(exited(Some(odd), png(1, 1)), 264, input), Small::Unavailable(Why::Now(_))), "{odd}");
            }
            assert!(matches!(verdict(RunOutcome::NotFound, 264, input), Small::Unavailable(Why::Now(_))));
            assert_eq!(verdict(RunOutcome::Failed("no room".into()), 264, input), Small::Unavailable(Why::Now("no room".into())));
        }
    }

    /// That this host makes none is believed of a program that has read
    /// nothing of an image, which is Brindle's own code and nothing else. One
    /// that has may be the image's, and only its image is lost by it.
    #[test]
    fn a_program_that_read_its_image_cant_say_that_the_host_makes_none() {
        let cant = || exited(Some(11), Vec::new());
        assert_eq!(verdict(cant(), 264, Input::Untouched), Small::Unavailable(Why::Ever("no filter".into())));
        assert_eq!(verdict(cant(), 264, Input::Read), Small::Undrawable);
    }

    /// A log's line stays one line, and does nothing to a terminal it is read
    /// in.
    #[test]
    fn what_a_program_says_is_bounded_and_harmless_in_a_log() {
        let said = |stderr: &[u8]| {
            let ran = RunOutcome::Exited { code: Some(11), stdout: Vec::new(), stderr: stderr.to_vec(), truncated: false };
            let Small::Unavailable(Why::Ever(why)) = verdict(ran, 264, Input::Untouched) else { panic!("not the host's") };
            why
        };
        assert_eq!(said(b" can't limit its memory: no\n"), "can't limit its memory: no");
        assert_eq!(said(b"a\nerror: core died\x1b[2J\x07\xff"), r"a\nerror: core died\u{1b}[2J\u{7}\u{fffd}");
        assert_eq!((said(&[b'\n'; 9000]).len(), said(&[b'x'; 9000]).len(), said(&[0x1b; 9000]).len()), (0, 200, 200 * 6));
    }

    #[test]
    fn each_status_has_its_code() {
        for status in Status::ALL {
            assert_eq!(Status::of(status.code()), Some(status));
        }
        assert_eq!(Status::of(1), None);
        assert_eq!((most(264), most(u32::MAX) >= most(512)), (344_320, true));
    }
}
