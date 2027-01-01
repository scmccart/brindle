//! The Linux platform layer: Unix sockets, `flock`, the double fork, PTYs,
//! programs on plain pipes (`piped`) and `poll(2)`.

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
pub mod pty;
pub mod store;
pub mod sys;
