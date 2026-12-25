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

/// What a run of the program for a picture within `edge` came to. One that
/// was killed, crashed, or took too long, has an image that can't be drawn.
pub fn verdict(ran: RunOutcome, edge: u32) -> Small {
    let (code, stdout, stderr, truncated) = match ran {
        RunOutcome::Exited { code, stdout, stderr, truncated } => (code, stdout, stderr, truncated),
        RunOutcome::TimedOut => return Small::Undrawable,
        RunOutcome::NotFound => return Small::Unavailable(Why::Now("the helper's own program isn't there".into())),
        RunOutcome::Failed(why) => return Small::Unavailable(Why::Now(why)),
    };
    let Some(code) = code else { return Small::Undrawable };
    match Status::of(code) {
        Some(Status::Drawn) if !truncated && is_small(&stdout, edge) => Small::Picture(stdout),
        Some(Status::Drawn | Status::Undrawable) => Small::Undrawable,
        Some(Status::CantShutIn) => {
            let why = String::from_utf8_lossy(&stderr);
            Small::Unavailable(Why::Ever(why.trim().chars().take(200).collect()))
        }
        // It never got so far as to read the image.
        None => Small::Unavailable(Why::Now(format!("the program that makes it ended with {code}"))),
    }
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

    #[test]
    fn an_answer_is_a_picture_only_when_it_is_a_png_of_the_size() {
        for (width, height) in [(264, 264), (1, 1), (264, 1)] {
            assert_eq!(verdict(exited(Some(0), png(width, height)), 264), Small::Picture(png(width, height)));
        }
        let gif = b"GIF89a\x01\0\x01\0".to_vec();
        for wrong in [png(265, 1), png(1, 265), png(0, 0), png(4000, 4000), png(264, 264)[..20].to_vec(), gif, Vec::new()] {
            assert_eq!(verdict(exited(Some(0), wrong), 264), Small::Undrawable);
        }
        let RunOutcome::Exited { code, stdout, stderr, .. } = exited(Some(0), png(1, 1)) else { unreachable!() };
        assert_eq!(verdict(RunOutcome::Exited { code, stdout, stderr, truncated: true }, 264), Small::Undrawable, "more than it may say");
    }

    /// What the image did to it is the image's fault; what kept it from
    /// starting, or from shutting itself in, isn't.
    #[test]
    fn a_program_that_failed_says_whose_fault_it_was() {
        assert_eq!(verdict(exited(Some(10), png(1, 1)), 264), Small::Undrawable);
        assert_eq!(verdict(exited(None, png(1, 1)), 264), Small::Undrawable, "killed");
        assert_eq!(verdict(RunOutcome::TimedOut, 264), Small::Undrawable);
        assert_eq!(verdict(exited(Some(11), Vec::new()), 264), Small::Unavailable(Why::Ever("no filter".into())));
        for odd in [1, 2, 101, 127, -1] {
            assert!(matches!(verdict(exited(Some(odd), png(1, 1)), 264), Small::Unavailable(Why::Now(_))), "{odd}");
        }
        assert!(matches!(verdict(RunOutcome::NotFound, 264), Small::Unavailable(Why::Now(_))));
        assert_eq!(verdict(RunOutcome::Failed("no room".into()), 264), Small::Unavailable(Why::Now("no room".into())));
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
