//! Environment construction shared by terminal sessions, agent sessions, and
//! remote relay launches.
//!
//! Pure: callers pass Brindle's environment and profiles as values; platform
//! case-sensitivity lives in [`platform`].

mod platform;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;

use crate::config::Profile;

pub use platform::LOCAL_ENV_IGNORES_CASE;

/// Environment for programs started by Brindle.
pub fn child_env(profile: &Profile) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Brindle"),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    env.extend(profile.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    env
}

/// `vars` with `set` over them; see `terminal::server_env`. An
/// agent's environment is merged the same way (`agent::spawn`).
pub(crate) fn merged_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    set: HashMap<String, String>,
    ignore_case: bool,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = vars
        .into_iter()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    for key in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
        env.remove(key);
    }
    if ignore_case {
        return merge_environment(env.into_iter().collect(), set.into_iter().collect())
            .into_iter()
            .collect();
    }
    env.extend(set);
    env
}

/// The variables for a child: `overrides` (the profile's, which win) and
/// then `inherited`, with names compared case-insensitively as Windows does,
/// sorted case-insensitively as `CreateProcessW` requires. Each name keeps
/// the case of the entry that won.
pub fn merge_environment<V>(
    inherited: Vec<(String, V)>,
    overrides: Vec<(String, V)>,
) -> Vec<(String, V)> {
    let mut merged: Vec<(String, V)> = Vec::new();
    for (name, value) in overrides.into_iter().chain(inherited) {
        if !merged
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(&name))
        {
            merged.push((name, value));
        }
    }
    merged.sort_by_cached_key(|(name, _)| name.to_uppercase());
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_entries_win_whatever_their_case() {
        let inherited = vec![
            ("Path".to_string(), "C:\\Windows"),
            ("TEMP".to_string(), "C:\\t"),
        ];
        let overrides = vec![("path".to_string(), "C:\\tools")];
        assert_eq!(
            merge_environment(inherited, overrides),
            [
                ("path".to_string(), "C:\\tools"),
                ("TEMP".to_string(), "C:\\t")
            ]
        );
    }

    #[test]
    fn environment_is_sorted_case_insensitively() {
        let inherited = vec![
            ("windir".to_string(), 1),
            ("ALLUSERSPROFILE".to_string(), 2),
            ("=C:".to_string(), 3),
            ("Path".to_string(), 4),
        ];
        let names: Vec<String> = merge_environment(inherited, vec![("TERM".to_string(), 5)])
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["=C:", "ALLUSERSPROFILE", "Path", "TERM", "windir"]);
    }

    /// Windows compares names case-insensitively, so a profile's `path`
    /// replaces Brindle's `Path` instead of joining it.
    #[test]
    fn windows_sessions_get_one_value_per_name_whatever_its_case() {
        let own = [("Path", "C:\\Windows"), ("TEMP", "C:\\t"), ("term", "dumb")]
            .map(|(key, value)| (OsString::from(key), OsString::from(value)));
        let set: HashMap<String, String> = [
            ("path".to_string(), "C:\\tools".to_string()),
            ("TERM".to_string(), "xterm-256color".to_string()),
        ]
        .into();
        let env = merged_env(own.clone(), set.clone(), true);
        let pairs: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("TEMP", "C:\\t"),
                ("TERM", "xterm-256color"),
                ("path", "C:\\tools")
            ]
        );
        // Elsewhere they are different variables.
        assert_eq!(merged_env(own, set, false).len(), 5);
    }
}
