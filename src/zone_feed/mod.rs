//! Plumbing shared between terminal and agent zones: bounded event gates,
//! UI-thread burst pacing, the sink fault switch, and shared zone events.

pub mod events;
pub mod pace;

use crate::notify::osc::Notice;

/// The fault switch server sinks read, named here so `--list-fault-switches`
/// and the readers share one constant.
pub const SINK_PANIC: &str = "BRINDLE_TEST_SINK_PANIC";

/// Events emitted by an agent zone into the workspace/zone tree layer, shared
/// in meaning with `TerminalEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum ZoneEvent {
    TitleChanged,
    Status(Option<Notice>),
}
