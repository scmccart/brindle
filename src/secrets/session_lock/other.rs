//! No workstation-lock events: an unlock lasts the run.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

pub fn watch() -> UnboundedReceiver<()> {
    unbounded().1
}
