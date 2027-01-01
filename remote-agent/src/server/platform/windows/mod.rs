//! The Windows platform layer: the event loop (`event_loop`, with its pipe
//! sources in `pipe`), the stream (`conn`), the pipe listener (`listen`),
//! the locks (`lock`), the directory (`dir`), starting roles (`daemon`),
//! the sessions' pseudoconsoles (`pty`) and programs on plain pipes
//! (`piped`). The core and the holders listen at their pipe names
//! (`brindle_remote_protocol::endpoint`).

mod bounded;
pub use bounded::run_bounded;
pub mod conn;
pub mod daemon;
pub mod dir;
pub mod event_loop;
pub mod files;
pub use files::{PATH_STYLE, is_own};
// Its item is the platform's; `platform::follow` is the neutral module that
// decides where a path goes.
mod follow;
pub use follow::follow_links;
pub mod listen;
pub mod lock;
// Its items are the platform's (`platform::spawn_piped`); `platform::piped`
// is the neutral module of what they decide.
mod piped;
pub use piped::{
    DIRECTORY_STYLE,
    PipeCommand,
    Piped,
    agent_directory,
    agent_home,
    required_directory,
    spawn_piped,
};
mod picture;
pub use picture::{MAKES_PICTURES, small_picture};
mod pipe;
pub mod pty;
pub mod store;
pub mod sys;
