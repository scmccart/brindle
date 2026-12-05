//! Helpers shared by this crate's unit tests: waits within a scaled limit
//! ([`wait`]), temporary directories with a cleanup guard ([`TempDir`]),
//! skips for want of a capability ([`capability`]) and, on Unix,
//! executables that can be run at once ([`write_executable`]).

// The real-process tests' file, shared by `#[path]` with no crate reference
// between the binaries (`ports R1`). Nothing here skips yet: the client's
// real-core tests will, for `built-helpers`.
#[allow(dead_code)]
#[path = "../../remote-agent/tests/support/capability.rs"]
pub mod capability;
mod dir;
#[cfg(unix)]
mod exec;
pub mod wait;

pub use dir::TempDir;
#[cfg(unix)]
pub use exec::write_executable;
