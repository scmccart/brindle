//! Helpers shared by this crate's unit tests: waits within a scaled limit
//! ([`wait`]), temporary directories with a cleanup guard ([`TempDir`]),
//! skips for want of a capability ([`capability`]) and, on Unix,
//! executables that can be run at once ([`write_executable`]).

// The real-process tests' file, shared by `#[path]` with no crate reference
// between the binaries (`ports R1`). The client's real-core fixture
// (`server::client::real_core`) skips for `built-helpers`.
#[path = "../../remote-agent/tests/support/capability.rs"]
pub mod capability;
pub mod a11y;
#[cfg(target_os = "linux")]
pub mod bus;
mod dir;
#[cfg(unix)]
mod exec;
pub mod wait;

pub use dir::TempDir;
#[cfg(unix)]
pub use exec::write_executable;
