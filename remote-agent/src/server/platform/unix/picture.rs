//! Small pictures on Linux (OpenSpec change `agents-small-thumbnails`,
//! design decisions 1 and 2): this binary again, in the role that shuts
//! itself in and decodes (`server/picture.rs`), given the copy as its input
//! and nothing else.

use std::io::Seek as _;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

use super::super::bounded::Trees;
use super::super::small::{self, Input, Small, Why};
use super::bounded;
use super::files::open_regular;
use crate::server::{fault, picture};

/// Whether this host makes small pictures.
pub const MAKES_PICTURES: bool = true;

/// Makes the picture of `copy` within `edge`. The copy is opened as a read
/// opens it: a regular file, and no link. The program is in `trees` while it
/// runs. Blocks: on a worker thread only.
pub fn small_picture(copy: &Path, edge: u32, trees: &Trees) -> Small {
    let Ok(mut image) = open_regular(copy) else {
        return Small::Gone;
    };
    let input = match image.try_clone() {
        Ok(input) => input,
        Err(error) => return Small::Unavailable(Why::Now(format!("can't give a program the image: {error}"))),
    };
    // The running binary, also once an upgrade put another in its place.
    let mut command = Command::new("/proc/self/exe");
    command.arg0("brindle-remote").args([picture::ROLE, &edge.to_string()]).current_dir("/").env_clear().stdin(input);
    if let Some(fault) = picture::fault() {
        command.env(fault::THUMBNAIL, fault);
    }
    let ran = bounded::run(command, picture::ROLE, small::TIME, small::most(edge), trees);
    let read = match image.stream_position() {
        Ok(0) => Input::Untouched,
        Ok(_) | Err(_) => Input::Read,
    };
    small::verdict(ran, edge, read)
}
