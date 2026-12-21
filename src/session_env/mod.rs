//! Environment construction shared by terminal sessions, agent sessions, and
//! remote relay launches.
//!
//! Pure: callers pass Brindle's environment and profiles as values; platform
//! case-sensitivity lives in [`platform`].

mod platform;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;

use crate::config::{Config, Profile, Remote};
use crate::secrets::plan::{self, Resolved, StartEnv};

pub use platform::{BaseEnvError, LOCAL_ENV_IGNORES_CASE, local_base};

/// The base environment a local start's variables go over (OpenSpec change
/// `windows-env-from-registry`): [`local_base`] reads it, on the start's own
/// thread.
#[derive(Debug, Default)]
pub struct LocalBase {
    /// The variables, `BRINDLE_*` of Brindle's own among them.
    pub vars: Vec<(OsString, OsString)>,
    /// Why the user's current variables weren't read, when `vars` is
    /// Brindle's own environment instead ([`base_failed_line`] says so).
    pub failed: Option<BaseEnvError>,
}

impl LocalBase {
    /// A base of exactly `vars`: a read that went well, for a test.
    #[cfg(test)]
    pub fn of(vars: Vec<(OsString, OsString)>) -> Self {
        Self { vars, failed: None }
    }
}

/// `base` with every variable of `own` (Brindle's own environment) whose name
/// starts with `BRINDLE_` laid over it, so Brindle's switches (`BRINDLE_LOG`,
/// `BRINDLE_NOTIFY_LOG`) and the test harness's `BRINDLE_TEST_*` reach the
/// programs it starts. Nothing else of `own` is kept. Names compare
/// case-insensitively (ASCII) when `ignore_case`, as Windows does: the prefix
/// and the variable a kept one replaces.
pub fn base_with_own(
    base: Vec<(OsString, OsString)>,
    own: impl IntoIterator<Item = (OsString, OsString)>,
    ignore_case: bool,
) -> Vec<(OsString, OsString)> {
    const PREFIX: &[u8] = b"BRINDLE_";
    let ours = |name: &OsString| {
        let bytes = name.as_encoded_bytes();
        bytes.len() >= PREFIX.len()
            && if ignore_case { bytes[..PREFIX.len()].eq_ignore_ascii_case(PREFIX) } else { &bytes[..PREFIX.len()] == PREFIX }
    };
    let same = |a: &OsString, b: &OsString| if ignore_case { a.eq_ignore_ascii_case(b) } else { a == b };
    let kept: Vec<(OsString, OsString)> = own.into_iter().filter(|(name, _)| ours(name)).collect();
    let mut vars: Vec<(OsString, OsString)> =
        base.into_iter().filter(|(name, _)| !kept.iter().any(|(own, _)| same(own, name))).collect();
    vars.extend(kept);
    vars
}

/// The base of a local start from what the seam read: `read`, the user's
/// current variables, with `own`'s `BRINDLE_*` over them
/// ([`base_with_own`]); or, when it failed, all of `own` and the failure,
/// so the start still runs and says why it got Brindle's own environment
/// (OpenSpec change `windows-env-from-registry`, decision 4).
pub fn base_from(
    read: Result<Vec<(OsString, OsString)>, BaseEnvError>,
    own: Vec<(OsString, OsString)>,
    ignore_case: bool,
) -> LocalBase {
    match read {
        Ok(base) => LocalBase { vars: base_with_own(base, own, ignore_case), failed: None },
        Err(error) => LocalBase { vars: own, failed: Some(error) },
    }
}

/// The notice line of a start that got Brindle's own environment because the
/// user's current variables couldn't be read: what it didn't get and why.
pub fn base_failed_line(error: &BaseEnvError) -> String {
    format!("couldn't read your current environment variables, so this program got Brindle's own: {error}")
}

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

/// The environment plan of a start of `profile` (OpenSpec change
/// `env-secrets`, decision 2): `config`'s `global_secrets`, then
/// `remote`'s `secrets` (the remote the start runs on, `None` on this
/// machine), then the profile's `env` and `secrets`. `ignore_case` is
/// whether the start's machine compares names case-insensitively.
pub fn start_env(config: &Config, remote: Option<&Remote>, profile: &Profile, ignore_case: bool) -> StartEnv {
    plan::merge(
        &config.global_secrets.map(),
        remote.map(|remote| remote.secrets.map()),
        &profile.env,
        profile.secrets.map(),
        ignore_case,
    )
}

/// `env`, a start's environment as built without secrets, with what
/// `resolved` gives laid over it: each variable a secret filled set to its
/// value, and each one it couldn't fill removed, so a variable a start maps
/// is never left with an inherited value (the unset line says it isn't
/// set). Names are compared case-insensitively when `ignore_case`.
pub fn with_secrets(env: &mut BTreeMap<String, String>, resolved: &Resolved, ignore_case: bool) {
    let same = |seen: &String, var: &str| if ignore_case { seen.eq_ignore_ascii_case(var) } else { seen == var };
    for unset in &resolved.unset {
        env.retain(|seen, _| !same(seen, unset.var.as_str()));
    }
    for (var, value) in &resolved.env {
        env.retain(|seen, _| !same(seen, var.as_str()));
        env.insert(var.as_str().to_string(), value.expose().to_string());
    }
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
        return merge_environment(env.into_iter().collect(), set.into_iter().collect()).into_iter().collect();
    }
    env.extend(set);
    env
}

/// The variables for a child: `overrides` (the profile's, which win) and
/// then `inherited`, with names compared case-insensitively as Windows does,
/// sorted case-insensitively as `CreateProcessW` requires. Each name keeps
/// the case of the entry that won.
pub fn merge_environment<V>(inherited: Vec<(String, V)>, overrides: Vec<(String, V)>) -> Vec<(String, V)> {
    let mut merged: Vec<(String, V)> = Vec::new();
    for (name, value) in overrides.into_iter().chain(inherited) {
        if !merged.iter().any(|(seen, _)| seen.eq_ignore_ascii_case(&name)) {
            merged.push((name, value));
        }
    }
    merged.sort_by_cached_key(|(name, _)| name.to_uppercase());
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::names::{EnvVar, SecretName, SecretValue};
    use crate::secrets::plan::{Unset, UnsetReason};

    /// `env-secrets` 3.3: a start's plan comes from the config's scopes
    /// (global, its remote, its profile), and the resolved values are laid
    /// over the environment built without them: a found secret replaces an
    /// inherited value, and one that couldn't be filled leaves the variable
    /// unset.
    #[test]
    fn a_starts_environment_is_its_plain_one_with_the_resolved_secrets_over_it() {
        let loaded = Config::parse(
            "global_secrets = [\"GITHUB_TOKEN\", \"MODEL_KEY\"]\n\n\
             [remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\nsecrets = { OPENAI_API_KEY = \"openai-work\" }\n\n\
             [[profiles]]\nname = \"home\"\nremote = \"a8\"\nenv = { MODEL_KEY = \"fake\" }\nsecrets = { OPENAI_API_KEY = \"openai-personal\" }\n",
        )
        .unwrap();
        let config = loaded.config;
        let profile = &config.profiles[0];
        let a8 = config.remote(&crate::config::RemoteName::new("a8").unwrap());
        let plan = start_env(&config, a8, profile, false);
        let var = |name: &str| EnvVar::parse(name).unwrap();
        let secret = |name: &str| SecretName::parse(name).unwrap();
        assert_eq!(plan.plain, BTreeMap::from([("MODEL_KEY".to_string(), "fake".to_string())]));
        assert_eq!(plan.wanted, [(var("GITHUB_TOKEN"), secret("GITHUB_TOKEN")), (var("OPENAI_API_KEY"), secret("openai-personal"))]);
        let mut env: BTreeMap<String, String> = child_env(profile).into_iter().collect();
        env.insert("GITHUB_TOKEN".into(), "inherited".into());
        let resolved = Resolved {
            env: vec![(var("OPENAI_API_KEY"), SecretValue::new("sk-personal".into()))],
            unset: vec![Unset { var: var("GITHUB_TOKEN"), secret: secret("GITHUB_TOKEN"), reason: UnsetReason::Locked }],
        };
        with_secrets(&mut env, &resolved, false);
        assert_eq!(env.get("OPENAI_API_KEY").map(String::as_str), Some("sk-personal"));
        assert_eq!(env.get("MODEL_KEY").map(String::as_str), Some("fake"));
        assert!(!env.contains_key("GITHUB_TOKEN"), "{env:?}");
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
    }

    /// On Windows a secret replaces a variable whatever its case.
    #[test]
    fn a_secret_replaces_a_variable_whatever_its_case_when_names_ignore_case() {
        let mut env = BTreeMap::from([("Openai_Api_Key".to_string(), "old".to_string())]);
        let var = EnvVar::parse("OPENAI_API_KEY").unwrap();
        let resolved = Resolved { env: vec![(var, SecretValue::new("sk".into()))], unset: Vec::new() };
        with_secrets(&mut env, &resolved, true);
        assert_eq!(env, BTreeMap::from([("OPENAI_API_KEY".to_string(), "sk".to_string())]));
    }

    #[test]
    fn profile_entries_win_whatever_their_case() {
        let inherited = vec![("Path".to_string(), "C:\\Windows"), ("TEMP".to_string(), "C:\\t")];
        let overrides = vec![("path".to_string(), "C:\\tools")];
        assert_eq!(merge_environment(inherited, overrides), [("path".to_string(), "C:\\tools"), ("TEMP".to_string(), "C:\\t")]);
    }

    #[test]
    fn environment_is_sorted_case_insensitively() {
        let inherited = vec![
            ("windir".to_string(), 1),
            ("ALLUSERSPROFILE".to_string(), 2),
            ("=C:".to_string(), 3),
            ("Path".to_string(), 4),
        ];
        let names: Vec<String> = merge_environment(inherited, vec![("TERM".to_string(), 5)]).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["=C:", "ALLUSERSPROFILE", "Path", "TERM", "windir"]);
    }

    fn os(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    fn texts(vars: &[(OsString, OsString)]) -> Vec<(&str, &str)> {
        let mut texts: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap())).collect();
        texts.sort_unstable();
        texts
    }

    /// `windows-env-from-registry` 1.1: Brindle's switches and the harness's
    /// fault switches go over the user's variables.
    #[test]
    fn brindles_own_variables_are_kept_over_the_base() {
        let base = os(&[("Path", "C:\\Windows"), ("BRINDLE_LOG", "old")]);
        let own = os(&[("BRINDLE_LOG", "debug"), ("BRINDLE_TEST_FAULT", "1"), ("Path", "C:\\launcher")]);
        assert_eq!(
            texts(&base_with_own(base, own, false)),
            [("BRINDLE_LOG", "debug"), ("BRINDLE_TEST_FAULT", "1"), ("Path", "C:\\Windows")]
        );
    }

    /// The launch's other variables (`FOO` set in the launching shell) don't
    /// reach the programs.
    #[test]
    fn the_launch_environment_is_dropped_but_for_brindles_own() {
        let own = os(&[("FOO", "1"), ("PATH", "/launcher"), ("BRINDLE_NOTIFY_LOG", "/tmp/n"), ("BRINDLEX", "2"), ("brindle_low", "3")]);
        assert_eq!(texts(&base_with_own(os(&[("USERPROFILE", "C:\\Users\\a")]), own, false)), [
            ("BRINDLE_NOTIFY_LOG", "/tmp/n"),
            ("USERPROFILE", "C:\\Users\\a"),
        ]);
    }

    /// On Windows a name is `BRINDLE_` in any case, and a kept variable
    /// replaces the base's of the same name in any case.
    #[test]
    fn brindle_names_compare_case_insensitively_when_names_do() {
        let base = os(&[("brindle_log", "from-registry"), ("TEMP", "C:\\t")]);
        let own = os(&[("Brindle_Log", "debug"), ("BRINDLE_X", "1")]);
        assert_eq!(
            texts(&base_with_own(base.clone(), own.clone(), true)),
            [("BRINDLE_X", "1"), ("Brindle_Log", "debug"), ("TEMP", "C:\\t")]
        );
        // Where names differ by case, `Brindle_Log` isn't Brindle's own.
        assert_eq!(
            texts(&base_with_own(base, own, false)),
            [("BRINDLE_X", "1"), ("TEMP", "C:\\t"), ("brindle_log", "from-registry")]
        );
    }

    #[test]
    fn a_base_read_has_brindles_own_over_it_and_no_failure() {
        let base = base_from(Ok(os(&[("Path", "C:\\a")])), os(&[("FOO", "1"), ("BRINDLE_LOG", "x")]), true);
        assert!(base.failed.is_none());
        assert_eq!(texts(&base.vars), [("BRINDLE_LOG", "x"), ("Path", "C:\\a")]);
    }

    /// Decision 4: a failed read starts the program with Brindle's own
    /// environment, whole, and keeps the failure for the notice.
    #[test]
    fn a_failed_read_falls_back_to_brindles_own_environment() {
        let error = BaseEnvError::Block(std::io::Error::other("no profile"));
        let base = base_from(Err(error), os(&[("FOO", "1"), ("BRINDLE_LOG", "x")]), true);
        assert_eq!(texts(&base.vars), [("BRINDLE_LOG", "x"), ("FOO", "1")]);
        let line = base_failed_line(base.failed.as_ref().expect("the failure is kept"));
        assert_eq!(
            line,
            "couldn't read your current environment variables, so this program got Brindle's own: \
             building the environment block failed: no profile"
        );
    }

    /// Windows compares names case-insensitively, so a profile's `path`
    /// replaces Brindle's `Path` instead of joining it.
    #[test]
    fn windows_sessions_get_one_value_per_name_whatever_its_case() {
        let own = [("Path", "C:\\Windows"), ("TEMP", "C:\\t"), ("term", "dumb")]
            .map(|(key, value)| (OsString::from(key), OsString::from(value)));
        let set: HashMap<String, String> =
            [("path".to_string(), "C:\\tools".to_string()), ("TERM".to_string(), "xterm-256color".to_string())].into();
        let env = merged_env(own.clone(), set.clone(), true);
        let pairs: Vec<(&str, &str)> = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        assert_eq!(pairs, [("TEMP", "C:\\t"), ("TERM", "xterm-256color"), ("path", "C:\\tools")]);
        // Elsewhere they are different variables.
        assert_eq!(merged_env(own, set, false).len(), 5);
    }
}
