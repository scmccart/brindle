//! Which permission rules a session gets, at its start and later, and which
//! ones each server should give the sessions that no window has (OpenSpec
//! change `agents-permission-rules`, design decision 8).
//!
//! A session keeps its profile's name alone. A start has the profile that was
//! chosen, so it takes that one's rules. Any later lookup is by the name, and
//! one that several profiles with rules have allows nothing
//! ([`crate::permission_rules::Named`]).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`): `main` and the zones
//! send what comes back.

use brindle_remote_protocol::client::RulesForm;

use crate::config::{Config, Profile, ProfileKind};
use crate::server::Host;
use crate::server::agent::ServerForms;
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

/// The rules of a session that starts with `profile`, the one that was chosen:
/// its own, also when another has its name.
pub fn form_of(settings: &Settings, profile: &Profile, host: &Host) -> RulesForm {
    let form = form_for(settings, &profile.name, host);
    match settings.has_config_error() {
        true => form,
        false => RulesForm { profile: profile.rules.form(), ..form },
    }
}

/// What each server should give the agent sessions that no window has, at a
/// start and after a reload: this machine's, and that of each remote that the
/// config has, or had `before`. An open zone follows the settings itself.
pub fn for_servers(before: Option<&Settings>, now: &Settings) -> Vec<(Host, ServerForms)> {
    let configs = before.into_iter().chain([now]).map(|settings| &settings.config);
    let mut hosts = vec![Host::Local];
    for host in configs.flat_map(remotes) {
        // By its keys too: the tabs open on a remote whose keys changed keep
        // the connection they have.
        if !hosts.iter().any(|held| target_of(held) == target_of(&host)) {
            hosts.push(host);
        }
    }
    let forms = |host: &Host| ServerForms {
        profiles: agent_profiles(&now.config).map(|name| (name.to_owned(), form_for(now, name, host))).collect(),
        // No profile has an empty name.
        other: form_for(now, "", host),
    };
    hosts.into_iter().map(|host| (host.clone(), forms(&host))).collect()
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

    fn is_broken(form: &RuleListForm) -> bool {
        matches!(form, RuleListForm::Broken { .. })
    }

    /// Every server gets every agent profile's rules, those with none too: a
    /// rule may have gone while Brindle was closed. A remote that went is told
    /// as well, since its connection may be open still.
    #[test]
    fn every_server_gets_every_profiles_rules() {
        let now = settings(&format!("{TWO}{RULE}"));
        let hosts = |before: Option<&Settings>, now: &Settings| -> Vec<String> {
            let servers = for_servers(before, now);
            servers.iter().map(|(host, _)| target_of(host).map_or("local".to_owned(), |(name, _)| name.to_owned())).collect()
        };
        assert_eq!(hosts(None, &now), ["local"]);
        let with_box = settings(&format!("{BOX}{TWO}"));
        assert_eq!(hosts(None, &with_box), ["local", "box"]);
        assert_eq!(hosts(Some(&with_box), &with_box), ["local", "box"], "once each");
        assert_eq!(hosts(Some(&with_box), &now), ["local", "box"]);
        let (_, forms) = &for_servers(None, &now)[0];
        let counts: Vec<(&str, usize)> = forms.profiles.iter().map(|(name, form)| (name.as_str(), form.profile.rules().len())).collect();
        assert_eq!(counts, [("Claude", 0), ("Codex", 1)]);
        assert_eq!((forms.of("codex"), forms.of("Codex").profile.rules().len()), (&form_for(&now, "Codex", &Host::Local), 1));
    }

    /// A profile that went leaves its sessions a broken list, and so does a
    /// config that can't be read any more, for both.
    #[test]
    fn what_isnt_known_any_more_is_sent_as_broken() {
        let one = settings("[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude\"\n");
        let (_, forms) = &for_servers(None, &one)[0];
        assert!(forms.of("Claude").is_none());
        assert!(!is_broken(&forms.of("Codex").global) && is_broken(&forms.of("Codex").profile));
        let report = ConfigReport { error: Some("bad".into()), ..ConfigReport::default() };
        let bad = Settings::new(Config::default(), report, Vec::new(), "/home/u/.config/brindle/config.toml".into())
            .with_state_dir(Some("/home/u/.local/state/brindle".into()));
        let (_, forms) = &for_servers(Some(&one), &bad)[0];
        assert!(is_broken(&forms.of("Claude").global) && is_broken(&forms.of("Claude").profile));
        let started = form_of(&bad, &one.config.profiles[0], &Host::Local);
        assert!(is_broken(&started.global) && is_broken(&started.profile));
    }

    /// Two agent profiles of one name: a start has the chosen one's rules, and
    /// a later lookup, which knows the name alone, allows nothing.
    #[test]
    fn a_start_has_the_chosen_profiles_rules_and_a_shared_name_none() {
        let settings = settings(&format!("{TWO}{RULE}").replace("name = \"Claude\"", "name = \"codex\""));
        let [first, second] = &settings.config.profiles[..] else { panic!("two") };
        let started = |profile| form_of(&settings, profile, &Host::Local).profile;
        assert_eq!((started(first), started(second).rules().len()), (RuleListForm::none(), 1));
        assert!(!is_broken(&started(second)));
        for name in ["codex", "Codex"] {
            assert!(is_broken(&form_for(&settings, name, &Host::Local).profile), "{name}");
            assert!(is_broken(&for_servers(None, &settings)[0].1.of(name).profile), "{name}");
        }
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
