//! Platform constants for session environment construction.

/// Whether a program's environment on this machine names its variables
/// case-insensitively, as Windows does: an agent's environment is merged
/// that way (`agent::spawn`).
#[cfg(windows)]
pub const LOCAL_ENV_IGNORES_CASE: bool = true;

/// Whether a program's environment on this machine names its variables
/// case-insensitively, as Windows does: an agent's environment is merged
/// that way (`agent::spawn`).
#[cfg(not(windows))]
pub const LOCAL_ENV_IGNORES_CASE: bool = false;
