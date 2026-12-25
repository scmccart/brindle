//! Small pictures on Windows (OpenSpec change `agents-small-thumbnails`,
//! design decision 9): none are made. Brindle draws a local agent's
//! thumbnails itself, and a remote is Linux.

use std::path::Path;

use super::super::bounded::Trees;
use super::super::small::{Small, Why};

/// Whether this host makes small pictures.
pub const MAKES_PICTURES: bool = false;

pub fn small_picture(_copy: &Path, _edge: u32, _trees: &Trees) -> Small {
    Small::Unavailable(Why::Ever("only a Linux host makes small pictures".into()))
}
