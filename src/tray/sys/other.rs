//! The background indicator where Brindle has none (macOS until
//! `port-to-macos` adds its menu-bar form): every item refuses with
//! `Unsupported`, and `tray::start::start_plan` never starts a tray here.

use std::io;
use std::path::Path;

use super::Event;
use crate::tray::model::View;

/// This platform shows no indicator.
pub const SUPPORTED: bool = false;

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "this platform has no background indicator")
}

#[derive(Clone)]
pub struct Waker;

impl Waker {
    pub fn wake(&self) {}
}

pub struct Indicator;

impl Indicator {
    pub fn new(_icons: &Path) -> io::Result<Indicator> {
        Err(unsupported())
    }

    pub fn waker(&self) -> Waker {
        Waker
    }

    pub fn show(&mut self, _view: &View) {}

    pub fn fail(&mut self, _text: &str) {}

    pub fn close(&mut self) {}

    pub fn next(&mut self) -> Event {
        Event::Woken
    }
}

pub fn start_detached(_exe: &Path, _app: &Path) -> io::Result<()> {
    Err(unsupported())
}

pub fn launch_step(_exe: &Path, _app: &Path) -> io::Result<()> {
    Err(unsupported())
}

pub fn daemonize(_log: &std::fs::File) -> io::Result<()> {
    Err(unsupported())
}

pub fn launch(_app: &Path, _args: &[String], _token: Option<&str>) -> io::Result<()> {
    Err(unsupported())
}

pub fn elevated() -> bool {
    false
}
