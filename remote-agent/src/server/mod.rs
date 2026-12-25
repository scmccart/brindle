//! The terminal server's processes: the core (`serve`) and the holder
//! (`hold`), with the pieces both use: the server directory, the detached
//! start, the build id, framed connections, the event loop and fault
//! confinement. What they need from the operating system is in
//! [`platform`]. On Linux, the relay (`relay`) reaches the core for a
//! client on another machine, and reads the login shell's environment
//! with [`login_env`]'s decisions, and `picture` makes the small picture of
//! one sent image, shut in. [`mcp`] is the MCP server that an agent
//! starts, which hands the files it sends to the core.

pub mod build_id;
pub mod check;
pub mod cli;
pub mod conn;
pub mod core;
pub mod daemon;
pub mod dir;
pub mod event_loop;
pub mod fault;
pub mod holder;
pub mod login_env;
pub mod mcp;
pub mod platform;
#[cfg(target_os = "linux")]
pub mod picture;
#[cfg(target_os = "linux")]
pub mod relay;
