//! A start's environment plan (OpenSpec change `env-secrets`, decisions 1
//! and 2): the scopes' mappings merged into what the start sets plainly and
//! the secrets it wants ([`StartEnv`]), and the wanted secrets with what the
//! store gave into the variables a start gets and those it goes without
//! ([`Resolved`]).
//!
//! Pure: the store's answers come in as values.

use std::collections::BTreeMap;

use super::lock::{Held, LockState, Seen, Unavailable, held_of};
use super::names::{EnvVar, SecretMap, SecretName, SecretValue};
use super::store::StoreError;

/// What a start sets in its program's environment beyond Brindle's own
/// variables: `plain`, its profile's `env`, and `wanted`, the variables a
/// secret fills, each with its secret's name. No variable is in both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartEnv {
    pub plain: BTreeMap<String, String>,
    pub wanted: Vec<(EnvVar, SecretName)>,
}

impl StartEnv {
    /// Whether the start needs the store: it wants a secret.
    pub fn needs_secrets(&self) -> bool {
        !self.wanted.is_empty()
    }
}

/// A variable's value before the merge splits them: plain, or a secret's.
#[derive(Clone)]
enum Source {
    Plain(String),
    Secret(SecretName),
}

/// The environment plan of a start: the global `global_secrets`, then its
/// remote's `secrets`, then its profile's `env` and `secrets`, a later
/// scope's variable replacing an earlier one's. Within the profile's scope a
/// variable is never in both (the config refuses it). With `ignore_case`
/// (this machine's variables on Windows) a later scope's variable replaces
/// an earlier one whatever its case.
pub fn merge(
    global: &SecretMap,
    remote: Option<&SecretMap>,
    profile_env: &BTreeMap<String, String>,
    profile_secrets: &SecretMap,
    ignore_case: bool,
) -> StartEnv {
    let mut layered: Vec<(String, Source)> = Vec::new();
    let mut set = |var: &str, source: Source| {
        let same = |seen: &String| if ignore_case { seen.eq_ignore_ascii_case(var) } else { seen == var };
        layered.retain(|(seen, _)| !same(seen));
        layered.push((var.to_string(), source));
    };
    let secrets = |map: &SecretMap| map.iter().map(|(var, name)| (var.clone(), name.clone())).collect::<Vec<_>>();
    for (var, name) in secrets(global).into_iter().chain(remote.map(secrets).unwrap_or_default()) {
        set(var.as_str(), Source::Secret(name));
    }
    for (var, value) in profile_env {
        set(var, Source::Plain(value.clone()));
    }
    for (var, name) in secrets(profile_secrets) {
        set(var.as_str(), Source::Secret(name));
    }
    let mut plan = StartEnv::default();
    for (var, source) in layered {
        match source {
            Source::Plain(value) => {
                plan.plain.insert(var, value);
            }
            Source::Secret(name) => {
                // Every name in a `SecretMap` was a valid variable.
                if let Ok(var) = EnvVar::parse(&var) {
                    plan.wanted.push((var, name));
                }
            }
        }
    }
    plan.wanted.sort();
    plan
}

/// Why a start goes without a variable it maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsetReason {
    /// Secrets are locked, and the store holds a Brindle secret an unlock
    /// would give.
    Locked,
    /// There is no store to read.
    Unavailable(Unavailable),
    /// The store holds no secret of that name.
    NotInStore,
    /// The store holds it but couldn't give it: a Windows value the Hello
    /// key can't decrypt any more (re-set it), or the store's own failure.
    Unreadable(String),
}

/// A variable a start goes without, its secret, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unset {
    pub var: EnvVar,
    pub secret: SecretName,
    pub reason: UnsetReason,
}

/// What the store said of one secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Found(SecretValue),
    Missing,
    /// The store was locked, and was read without a prompt: the start goes
    /// without it (the lock decides why, [`super::lock::after_read`]),
    /// never an unreadable secret.
    Locked,
    /// There is no store.
    NoStore(Unavailable),
    Unreadable(String),
}

/// What a store read is to a start.
pub fn lookup(read: Result<Option<SecretValue>, StoreError>) -> Lookup {
    match read {
        Ok(Some(value)) => Lookup::Found(value),
        Ok(None) => Lookup::Missing,
        Err(StoreError::Locked) => Lookup::Locked,
        Err(StoreError::Unavailable(why)) => Lookup::NoStore(why),
        Err(error @ (StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_))) => {
            Lookup::Unreadable(error.to_string())
        }
    }
}

/// Whether any read of `looked_up` found the store locked.
pub fn found_locked(looked_up: &BTreeMap<SecretName, Lookup>) -> bool {
    looked_up.values().any(|lookup| matches!(lookup, Lookup::Locked))
}

/// `looked_up` once the locked store is known to hold no Brindle secret:
/// each read that found it locked is a missing secret, since no unlock
/// would give it.
pub fn locked_as_missing(looked_up: BTreeMap<SecretName, Lookup>) -> BTreeMap<SecretName, Lookup> {
    looked_up
        .into_iter()
        .map(|(name, lookup)| match lookup {
            Lookup::Locked => (name, Lookup::Missing),
            other @ (Lookup::Found(_) | Lookup::Missing | Lookup::NoStore(_) | Lookup::Unreadable(_)) => (name, other),
        })
        .collect()
}

/// What a start gets: the variables its secrets fill, and those it goes
/// without, in its variables' order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolved {
    pub env: Vec<(EnvVar, SecretValue)>,
    pub unset: Vec<Unset>,
}

/// The wanted variables with the store's answer for each secret, from
/// `looked_up`; a secret with no answer there is missing.
pub fn resolve(wanted: &[(EnvVar, SecretName)], looked_up: &BTreeMap<SecretName, Lookup>) -> Resolved {
    let mut resolved = Resolved::default();
    for (var, secret) in wanted {
        let unset = |reason| Unset { var: var.clone(), secret: secret.clone(), reason };
        match looked_up.get(secret) {
            Some(Lookup::Found(value)) => resolved.env.push((var.clone(), value.clone())),
            Some(Lookup::Missing) | None => resolved.unset.push(unset(UnsetReason::NotInStore)),
            Some(Lookup::Locked) => resolved.unset.push(unset(UnsetReason::Locked)),
            Some(Lookup::NoStore(why)) => resolved.unset.push(unset(UnsetReason::Unavailable(why.clone()))),
            Some(Lookup::Unreadable(why)) => resolved.unset.push(unset(UnsetReason::Unreadable(why.clone()))),
        }
    }
    resolved
}

/// The wanted variables, every one unset for `reason`: a start released
/// without its secrets.
pub fn without(wanted: &[(EnvVar, SecretName)], reason: &UnsetReason) -> Resolved {
    let unset = wanted
        .iter()
        .map(|(var, secret)| Unset { var: var.clone(), secret: secret.clone(), reason: reason.clone() })
        .collect();
    Resolved { env: Vec::new(), unset }
}

/// Why a start that needs a secret waits instead of starting
/// (OpenSpec change `secrets-editors-and-global-switch`, decision 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitReason {
    /// Secrets are locked, and the store holds a Brindle secret an unlock
    /// would give. `failed` is why the last unlock failed, if it did.
    Locked { failed: Option<String> },
    /// An unlock (or a check an Unlock started) is in progress.
    Unlocking,
    /// There is no store, for a reason that can pass, while a Brindle
    /// secret is known to be held.
    Unavailable(Unavailable),
}

/// What a start that wants secrets does in a lock state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    /// Read the store now, without a prompt (a store that is open, or
    /// whose lock isn't known to hold anything yet: what the read finds
    /// settles it, [`held_back`]).
    Read,
    /// Hold the start until the store can give its secrets.
    Wait(WaitReason),
    /// Go without, saying why: there is no store on this platform.
    Without(UnsetReason),
}

impl Gate {
    /// Whether the start would wait for an unlock: what a limit reader
    /// (not a program the person waits on) skips for, to ask again at its
    /// next trigger (`secrets-editors-and-global-switch`, decision 4).
    pub fn waits(&self) -> bool {
        match self {
            Gate::Wait(_) => true,
            Gate::Read | Gate::Without(_) => false,
        }
    }
}

/// What a start does in `state`. `wants_secrets` is whether it wants any;
/// `flag` is the saved "holds a Brindle secret" flag, which says whether a
/// store that isn't there held one ([`held_of`]: with no flag, a mapped
/// secret counts as held).
pub fn gate(state: &LockState, wants_secrets: bool, flag: Option<bool>) -> Gate {
    if !wants_secrets {
        return Gate::Read;
    }
    let held_when_gone = held_of(Seen::Locked { flag }, true) == Held::Secrets;
    match state {
        LockState::Locked { held: Held::Secrets, failed } => Gate::Wait(WaitReason::Locked { failed: failed.clone() }),
        LockState::Unlocking { held: Held::Secrets } => Gate::Wait(WaitReason::Unlocking),
        LockState::Locked { held: Held::Empty | Held::Unknown, .. }
        | LockState::Unlocking { held: Held::Empty | Held::Unknown }
        | LockState::Unlocked { .. }
        | LockState::CheckingFirst => Gate::Read,
        LockState::Unavailable(why) | LockState::Finding(why) if !why.passes() => {
            Gate::Without(UnsetReason::Unavailable(why.clone()))
        }
        LockState::Unavailable(why) if held_when_gone => Gate::Wait(WaitReason::Unavailable(why.clone())),
        LockState::Finding(_) if held_when_gone => Gate::Wait(WaitReason::Unlocking),
        // Not held: a read checks for the store first, and goes without if
        // it still isn't there.
        LockState::Unavailable(_) | LockState::Finding(_) => Gate::Read,
    }
}

/// Whether a read's `resolved` leaves the start waiting: the store was found
/// locked (an unlock would give the secret), or isn't there for a reason
/// that can pass while a Brindle secret is held (`flag`, as [`gate`]).
pub fn held_back(resolved: &Resolved, flag: Option<bool>) -> Option<WaitReason> {
    let held_when_gone = held_of(Seen::Locked { flag }, true) == Held::Secrets;
    resolved.unset.iter().find_map(|unset| match &unset.reason {
        UnsetReason::Locked => Some(WaitReason::Locked { failed: None }),
        UnsetReason::Unavailable(why) if why.passes() && held_when_gone => Some(WaitReason::Unavailable(why.clone())),
        UnsetReason::Unavailable(_) | UnsetReason::NotInStore | UnsetReason::Unreadable(_) => None,
    })
}

/// The distinct secrets `wanted` names, to look up once each.
pub fn secrets_of<'a>(wanted: impl IntoIterator<Item = &'a (EnvVar, SecretName)>) -> Vec<SecretName> {
    let mut names: Vec<SecretName> = wanted.into_iter().map(|(_, name)| name.clone()).collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> SecretMap {
        SecretMap::of(pairs.iter().map(|(v, n)| (EnvVar::parse(v).unwrap(), SecretName::parse(n).unwrap())))
    }

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn wanted(plan: &StartEnv) -> Vec<(String, String)> {
        plan.wanted.iter().map(|(v, n)| (v.to_string(), n.to_string())).collect()
    }

    fn pair(var: &str, name: &str) -> (String, String) {
        (var.to_string(), name.to_string())
    }

    /// A limit reader skips where a start would wait, and reads otherwise.
    #[test]
    fn a_limit_reader_skips_only_where_a_start_waits() {
        assert!(gate(&LockState::locked(Held::Secrets), true, None).waits());
        assert!(gate(&LockState::Unlocking { held: Held::Secrets }, true, None).waits());
        assert!(!gate(&LockState::Unlocked { held: Held::Secrets }, true, None).waits());
        assert!(!gate(&LockState::locked(Held::Empty), true, None).waits());
        assert!(!gate(&LockState::Unavailable(Unavailable::Unsupported), true, None).waits());
        assert!(!gate(&LockState::locked(Held::Secrets), false, None).waits(), "nothing wanted");
    }

    /// `configuration`'s "Global mapping".
    #[test]
    fn a_global_mapping_applies_to_every_start() {
        let plan = merge(&map(&[("GITHUB_TOKEN", "github")]), None, &env(&[]), &map(&[]), false);
        assert_eq!(wanted(&plan), [pair("GITHUB_TOKEN", "github")]);
        assert!(plan.plain.is_empty());
    }

    /// `configuration`'s "Profile wins".
    #[test]
    fn a_profile_mapping_wins_over_the_global_one() {
        let plan = merge(
            &map(&[("OPENAI_API_KEY", "openai-work")]),
            None,
            &env(&[]),
            &map(&[("OPENAI_API_KEY", "openai-personal")]),
            false,
        );
        assert_eq!(wanted(&plan), [pair("OPENAI_API_KEY", "openai-personal")]);
    }

    /// `configuration`'s "Plain value in a later scope wins": no secret is
    /// looked up for it.
    #[test]
    fn a_plain_value_in_the_profile_wins_over_a_global_secret() {
        let plan = merge(&map(&[("MODEL_KEY", "model")]), None, &env(&[("MODEL_KEY", "fake")]), &map(&[]), false);
        assert!(!plan.needs_secrets(), "{plan:?}");
        assert_eq!(plan.plain, env(&[("MODEL_KEY", "fake")]));
    }

    /// `remote-connections`' "Remote secret" and "Profile over remote".
    #[test]
    fn a_remote_mapping_sits_over_the_global_one_and_under_the_profiles() {
        let global = map(&[("OPENAI_API_KEY", "openai-global"), ("GITHUB_TOKEN", "github")]);
        let remote = map(&[("OPENAI_API_KEY", "openai-work")]);
        let plan = merge(&global, Some(&remote), &env(&[]), &map(&[]), false);
        assert_eq!(wanted(&plan), [pair("GITHUB_TOKEN", "github"), pair("OPENAI_API_KEY", "openai-work")]);
        let home = merge(&global, Some(&remote), &env(&[]), &map(&[("OPENAI_API_KEY", "openai-personal")]), false);
        assert_eq!(wanted(&home), [pair("GITHUB_TOKEN", "github"), pair("OPENAI_API_KEY", "openai-personal")]);
    }

    #[test]
    fn a_later_scope_replaces_a_variable_of_another_case_where_case_is_ignored() {
        let plan = merge(&map(&[("openai_api_key", "openai")]), None, &env(&[("OPENAI_API_KEY", "x")]), &map(&[]), true);
        assert!(!plan.needs_secrets());
        let both = merge(&map(&[("openai_api_key", "openai")]), None, &env(&[("OPENAI_API_KEY", "x")]), &map(&[]), false);
        assert_eq!(wanted(&both), [pair("openai_api_key", "openai")]);
    }

    #[test]
    fn a_profile_without_mappings_needs_no_secrets() {
        let plan = merge(&map(&[]), None, &env(&[("A", "1")]), &map(&[]), false);
        assert!(!plan.needs_secrets());
        assert_eq!(plan.plain, env(&[("A", "1")]));
    }

    fn name(text: &str) -> SecretName {
        SecretName::parse(text).unwrap()
    }

    #[test]
    fn resolving_fills_what_the_store_has_and_names_what_it_lacks() {
        let plan = merge(&map(&[("A", "a"), ("B", "b"), ("C", "c"), ("D", "a")]), None, &env(&[]), &map(&[]), false);
        let looked_up = BTreeMap::from([
            (name("a"), Lookup::Found(SecretValue::new("va".into()))),
            (name("b"), Lookup::Missing),
            (name("c"), Lookup::Unreadable("re-set it".into())),
        ]);
        let resolved = resolve(&plan.wanted, &looked_up);
        let filled: Vec<(&str, &str)> = resolved.env.iter().map(|(v, s)| (v.as_str(), s.expose())).collect();
        assert_eq!(filled, [("A", "va"), ("D", "va")]);
        let reasons: Vec<(&str, &UnsetReason)> = resolved.unset.iter().map(|u| (u.var.as_str(), &u.reason)).collect();
        assert_eq!(reasons, [("B", &UnsetReason::NotInStore), ("C", &UnsetReason::Unreadable("re-set it".into()))]);
        assert_eq!(secrets_of(&plan.wanted), [name("a"), name("b"), name("c")]);
    }

    /// A read that found the store locked isn't an unreadable secret: the
    /// start goes without it as locked, or as missing once the store is
    /// known to hold no Brindle secret; no store is no store.
    #[test]
    fn a_read_that_found_the_store_locked_goes_without_as_locked_or_missing() {
        assert_eq!(lookup(Err(StoreError::Locked)), Lookup::Locked);
        assert_eq!(lookup(Ok(None)), Lookup::Missing);
        assert!(matches!(lookup(Err(StoreError::Undecryptable)), Lookup::Unreadable(_)));
        assert_eq!(
            lookup(Err(StoreError::Unavailable(Unavailable::NoSecretService))),
            Lookup::NoStore(Unavailable::NoSecretService)
        );
        assert_eq!(lookup(Ok(Some(SecretValue::new("v".into())))), Lookup::Found(SecretValue::new("v".into())));
        let plan = merge(&map(&[("A", "a"), ("B", "b")]), None, &env(&[]), &map(&[]), false);
        let locked = BTreeMap::from([(name("a"), Lookup::Found(SecretValue::new("va".into()))), (name("b"), Lookup::Locked)]);
        assert!(found_locked(&locked));
        let resolved = resolve(&plan.wanted, &locked);
        assert_eq!(resolved.unset.iter().map(|u| &u.reason).collect::<Vec<_>>(), [&UnsetReason::Locked]);
        let missing = locked_as_missing(locked);
        assert!(!found_locked(&missing));
        let resolved = resolve(&plan.wanted, &missing);
        assert_eq!(resolved.unset.iter().map(|u| &u.reason).collect::<Vec<_>>(), [&UnsetReason::NotInStore]);
        let gone = BTreeMap::from([(name("a"), Lookup::NoStore(Unavailable::NoSecretService))]);
        let resolved = resolve(&plan.wanted, &gone);
        assert_eq!(resolved.unset[0].reason, UnsetReason::Unavailable(Unavailable::NoSecretService));
    }

    const EVERY_HELD: [Held; 3] = [Held::Unknown, Held::Empty, Held::Secrets];

    /// `secrets`' "A start waits while secrets are locked": each lock state
    /// with each held knowledge, for a start that wants a secret.
    #[test]
    fn a_start_waits_only_where_an_unlock_would_give_its_secret() {
        for held in EVERY_HELD {
            let waits = held == Held::Secrets;
            assert_eq!(
                gate(&LockState::locked(held), true, None),
                if waits { Gate::Wait(WaitReason::Locked { failed: None }) } else { Gate::Read },
                "locked, {held:?}"
            );
            assert_eq!(
                gate(&LockState::Unlocking { held }, true, None),
                if waits { Gate::Wait(WaitReason::Unlocking) } else { Gate::Read },
                "unlocking, {held:?}"
            );
            assert_eq!(gate(&LockState::Unlocked { held }, true, None), Gate::Read, "unlocked, {held:?}");
        }
        assert_eq!(gate(&LockState::CheckingFirst, true, None), Gate::Read);
    }

    /// A start that wants no secret never waits, whatever the lock says.
    #[test]
    fn a_start_that_wants_nothing_reads_nothing_and_never_waits() {
        for state in [HELD_STATE, LockState::Unavailable(Unavailable::NoSecretService), LockState::Unavailable(Unavailable::Unsupported)] {
            assert_eq!(gate(&state, false, Some(true)), Gate::Read);
        }
    }

    /// `secrets`' "No store": a reason that can pass waits while a secret
    /// is held (the flag says so, or says nothing and a secret is mapped),
    /// and reads (checking first) when the flag says none; a platform with
    /// no store goes without.
    #[test]
    fn an_absent_store_waits_only_for_a_reason_that_passes_while_a_secret_is_held() {
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into())] {
            for (flag, waits) in [(Some(true), true), (None, true), (Some(false), false)] {
                let expected = if waits { Gate::Wait(WaitReason::Unavailable(why.clone())) } else { Gate::Read };
                assert_eq!(gate(&LockState::Unavailable(why.clone()), true, flag), expected, "{why:?} {flag:?}");
                let finding = if waits { Gate::Wait(WaitReason::Unlocking) } else { Gate::Read };
                assert_eq!(gate(&LockState::Finding(why.clone()), true, flag), finding, "finding {why:?} {flag:?}");
            }
        }
        for flag in [None, Some(true), Some(false)] {
            let without = Gate::Without(UnsetReason::Unavailable(Unavailable::Unsupported));
            assert_eq!(gate(&LockState::Unavailable(Unavailable::Unsupported), true, flag), without);
            assert_eq!(gate(&LockState::Finding(Unavailable::Unsupported), true, flag), without);
        }
    }

    const HELD_STATE: LockState = LockState::locked(Held::Secrets);

    /// A read that found the store locked leaves the start waiting, and so
    /// does one that found no store for a reason that passes while a secret
    /// is held; a missing or unreadable secret never does. A missing secret
    /// in an unlocked store reads (`configuration`'s "missing" line).
    #[test]
    fn a_read_that_found_the_store_locked_or_gone_leaves_the_start_waiting() {
        let wanted = vec![(EnvVar::parse("A").unwrap(), name("a"))];
        let locked = resolve(&wanted, &BTreeMap::from([(name("a"), Lookup::Locked)]));
        assert_eq!(held_back(&locked, Some(false)), Some(WaitReason::Locked { failed: None }));
        let gone = without(&wanted, &UnsetReason::Unavailable(Unavailable::NoWindowsHello));
        assert_eq!(held_back(&gone, Some(true)), Some(WaitReason::Unavailable(Unavailable::NoWindowsHello)));
        assert_eq!(held_back(&gone, None), Some(WaitReason::Unavailable(Unavailable::NoWindowsHello)));
        assert_eq!(held_back(&gone, Some(false)), None);
        let unsupported = without(&wanted, &UnsetReason::Unavailable(Unavailable::Unsupported));
        assert_eq!(held_back(&unsupported, Some(true)), None);
        let missing = resolve(&wanted, &BTreeMap::from([(name("a"), Lookup::Missing)]));
        assert_eq!(held_back(&missing, Some(true)), None);
        let unreadable = resolve(&wanted, &BTreeMap::from([(name("a"), Lookup::Unreadable("x".into()))]));
        assert_eq!(held_back(&unreadable, Some(true)), None);
        let found = resolve(&wanted, &BTreeMap::from([(name("a"), Lookup::Found(SecretValue::new("v".into())))]));
        assert_eq!(held_back(&found, Some(true)), None);
    }

    #[test]
    fn a_start_released_without_its_secrets_names_each_variable_and_the_reason() {
        let plan = merge(&map(&[("A", "a"), ("B", "b")]), None, &env(&[]), &map(&[]), false);
        let resolved = without(&plan.wanted, &UnsetReason::Locked);
        assert!(resolved.env.is_empty());
        assert_eq!(resolved.unset.len(), 2);
        assert!(resolved.unset.iter().all(|u| u.reason == UnsetReason::Locked));
    }
}
