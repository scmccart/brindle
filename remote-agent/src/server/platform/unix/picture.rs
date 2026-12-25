//! Small pictures on Linux (OpenSpec change `agents-small-thumbnails`,
//! design decisions 1 and 2): this binary again, in the role that shuts
//! itself in and decodes (`server/picture.rs`), given the copy as its input
//! and nothing else.

use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

use super::super::bounded::Trees;
use super::super::small::{self, Small};
use super::bounded;
use super::files::open_regular;
use crate::server::{fault, picture};

/// Whether this host makes small pictures.
pub const MAKES_PICTURES: bool = true;

/// Makes the picture of `copy` within `edge`. The copy is opened as a read
/// opens it: a regular file, and no link. The program is in `trees` while it
/// runs. Blocks: on a worker thread only.
pub fn small_picture(copy: &Path, edge: u32, trees: &Trees) -> Small {
    let Ok(image) = open_regular(copy) else {
        return Small::Gone;
    };
    // The running binary, also once an upgrade put another in its place.
    let mut command = Command::new("/proc/self/exe");
    command.arg0("brindle-remote").args([picture::ROLE, &edge.to_string()]).current_dir("/").env_clear().stdin(image);
    if let Some(fault) = picture::fault() {
        command.env(fault::THUMBNAIL, fault);
    }
    small::verdict(bounded::run(command, picture::ROLE, small::TIME, small::most(edge), trees), edge)
}
