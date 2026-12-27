//! Which permission rules a session gets, and which sessions get new ones
//! when the config changed (OpenSpec change `agents-permission-rules`, design
//! decision 8).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`): `main` and the zones
//! send what comes back.

use brindle_remote_protocol::client::RulesForm;

use crate::config::{Config, ProfileKind};
use crate::server::Host;
use crate::settings::Settings;

/// The rules of a session of the profile called `profile` on `host`, as the
/// config is now.
pub fn form_for(settings: &Settings, profile: &str, host: &Host) -> RulesForm {
    let remote = match host {
        Host::Local => None,
        Host::Remote { name, .. } => Some(name.as_str()),
    };
    settings.rules_form(profile, remote)
}

/// The rules that a reload from `before` to `now` changed: for each endpoint
/// that either config knows, each profile whose sessions there get other rules
/// than before. A profile that went is among them, and its sessions get a
/// broken list in its place, so that nothing is allowed by a rule of a profile
/// that isn't there. For the sessions that no window has: an open zone follows
/// the settings itself.
pub fn changed(before: &Settings, now: &Settings) -> Vec<(Host, Vec<(String, RulesForm)>)> {
    let mut names: Vec<&str> = Vec::new();
    for name in agent_profiles(&before.config).chain(agent_profiles(&now.config)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let differs = |host: &Host| {
        let of = |name: &&str| {
            let form = form_for(now, name, host);
            (form != form_for(before, name, host)).then(|| ((*name).to_owned(), form))
        };
        names.iter().filter_map(of).collect::<Vec<_>>()
    };
    let hosts = std::iter::once(Host::Local).chain(remotes(&before.config)).chain(remotes(&now.config));
    let mut changed: Vec<(Host, Vec<(String, RulesForm)>)> = Vec::new();
    for host in hosts {
        // By its keys too: the tabs open on a remote whose keys changed keep
        // the connection they have.
        let is_known = changed.iter().any(|(held, _)| target_of(held) == target_of(&host));
        let rules = if is_known { Vec::new() } else { differs(&host) };
        if !rules.is_empty() {
            changed.push((host, rules));
        }
    }
    changed
}

fn agent_profiles(config: &Config) -> impl Iterator<Item = &str> {
    config.profiles.iter().filter(|profile| profile.kind() == ProfileKind::Agent).map(|profile| profile.name.as_str())
}

fn remotes(config: &Config) -> impl Iterator<Item = Host> {
    config.remotes.iter().map(|(name, remote)| Host::Remote { name: name.clone(), target: remote.target.clone() })
}

fn target_of(host: &Host) -> Option<(&str, &crate::config::RemoteTarget)> {
    match host {
        Host::Local => None,
        Host::Remote { name, target } => Some((name.as_str(), target)),
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::RuleListForm;

    use super::*;
    use crate::config::ConfigReport;

    const TWO: &str = "
[[profiles]]
name = \"Claude\"
type = \"agent\"
command = \"claude\"

[[profiles]]
name = \"Codex\"
type = \"agent\"
command = \"codex\"
";
    const RULE: &str = "\n[[profiles.rules]]\ndecision = \"allow\"\nwhen = 'runs(\"ls\")'\n";
    const BOX: &str = "\n[remotes.box]\ntype = \"ssh\"\nhost = \"box\"\n";

    fn settings(text: &str) -> Settings {
        let loaded = Config::parse(text).expect("it loads");
        Settings::new(loaded.config, ConfigReport::default(), Vec::new(), "/home/u/.config/brindle/config.toml".into())
            .with_state_dir(Some("/home/u/.local/state/brindle".into()))
    }

    fn names(changed: &[(Host, Vec<(String, RulesForm)>)]) -> Vec<(String, Vec<&str>)> {
        let host = |host: &Host| target_of(host).map_or("local".to_owned(), |(name, _)| name.to_owned());
        changed.iter().map(|(of, rules)| (host(of), rules.iter().map(|(name, _)| name.as_str()).collect())).collect()
    }

    /// The same config, or a change of something else, sends nothing; a rule
    /// of one profile goes to its sessions on every endpoint, and a global one
    /// to every agent profile's.
    #[test]
    fn a_reload_sends_only_the_rules_that_changed() {
        let before = settings(&format!("{BOX}{TWO}"));
        assert!(changed(&before, &settings(&format!("scrollback_lines = 5\n{BOX}{TWO}"))).is_empty());
        let one = changed(&before, &settings(&format!("{BOX}{TWO}{RULE}")));
        assert_eq!(names(&one), [("local".to_owned(), vec!["Codex"]), ("box".to_owned(), vec!["Codex"])]);
        let global = settings(&format!("[[agent.rules]]\ndecision = \"deny\"\nwhen = 'mentions(\"rm\")'\n{BOX}{TWO}"));
        let all = changed(&before, &global);
        assert_eq!(names(&all), [("local".to_owned(), vec!["Claude", "Codex"]), ("box".to_owned(), vec!["Claude", "Codex"])]);
        // Taken away again: an empty list, which is said.
        let gone = changed(&global, &before);
        assert!(gone.iter().flat_map(|(_, rules)| rules).all(|(_, form)| form.is_none()));
        assert_eq!(names(&gone), names(&all));
    }

    /// A profile that went leaves its detached sessions a broken list, and so
    /// does a config that can't be read any more, for both.
    #[test]
    fn what_isnt_known_any_more_is_sent_as_broken() {
        let is_broken = |form: &RuleListForm| matches!(form, RuleListForm::Broken { .. });
        let before = settings(&format!("{TWO}{RULE}"));
        let one = settings("[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude\"\n");
        let went = changed(&before, &one);
        assert_eq!(names(&went), [("local".to_owned(), vec!["Codex"])]);
        assert!(!is_broken(&went[0].1[0].1.global) && is_broken(&went[0].1[0].1.profile));
        let report = ConfigReport { error: Some("bad".into()), ..ConfigReport::default() };
        let bad = Settings::new(Config::default(), report, Vec::new(), "/home/u/.config/brindle/config.toml".into())
            .with_state_dir(Some("/home/u/.local/state/brindle".into()));
        let lost = changed(&before, &bad);
        assert_eq!(names(&lost), [("local".to_owned(), vec!["Claude", "Codex"])]);
        assert!(lost[0].1.iter().all(|(_, form)| is_broken(&form.global) && is_broken(&form.profile)));
    }

    /// Only a session on this machine is told where Brindle's files are.
    #[test]
    fn a_form_says_its_host_and_brindles_own_places() {
        let settings = settings(&format!("{BOX}{TWO}"));
        let here = form_for(&settings, "claude", &Host::Local);
        assert_eq!((here.host.as_str(), &here.own[..]), ("local", &["/home/u/.config/brindle".to_owned(), "/home/u/.local/state/brindle".to_owned()][..]));
        let there = form_for(&settings, "Claude", &remotes(&settings.config).next().expect("the remote"));
        assert_eq!((there.host.as_str(), there.own.len()), ("box", 0));
        assert!(here.is_none() && there.is_none());
    }
}
