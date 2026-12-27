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

use crate::config::{Profile, ProfileKind};
use crate::server::Host;
use crate::server::agent::{ConfigForms, ServerForms};
use crate::settings::Settings;

/// The rules of a session of the profile called `profile` on `host`, as the
/// config is now.
pub fn form_for(settings: &Settings, profile: &str, host: &Host) -> RulesForm {
    settings.rules_form(profile, remote_of(host))
}

/// The rules of a session that starts with `profile`, the one that was chosen:
/// its own, also when another has its name.
pub fn form_of(settings: &Settings, profile: &Profile, host: &Host) -> RulesForm {
    let form = form_for(settings, &profile.name, host);
    if settings.has_config_error() || !settings.config.has_server(remote_of(host)) {
        return form;
    }
    RulesForm { profile: profile.rules.form(), ..form }
}

/// What every server there may be should give the agent sessions that no window
/// has, from the settings alone: not from what they were, nor from which
/// servers Brindle knows. An open zone follows the settings itself.
pub fn for_servers(settings: &Settings) -> ConfigForms {
    let profiles = settings.config.profiles.iter().filter(|profile| profile.kind() == ProfileKind::Agent);
    let names: Vec<&str> = profiles.map(|profile| profile.name.as_str()).collect();
    let of = |remote: Option<&str>| ServerForms {
        profiles: names.iter().map(|name| ((*name).to_owned(), settings.rules_form(name, remote))).collect(),
        // No profile has an empty name.
        other: settings.rules_form("", remote),
    };
    ConfigForms {
        local: of(None),
        remotes: settings.config.remotes.keys().map(|name| (name.as_str().to_owned(), of(Some(name.as_str())))).collect(),
        // Nor has a remote.
        elsewhere: settings.rules_form("", Some("")),
    }
}

fn remote_of(host: &Host) -> Option<&str> {
    match host {
        Host::Local => None,
        Host::Remote { name, .. } => Some(name.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::RuleListForm;

    use super::*;
    use crate::config::{Config, ConfigReport};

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

    /// Every server that the config has gets every agent profile's rules, those
    /// with none too: a rule may have gone while Brindle was closed. Any other
    /// server, whether it was in the config once or never, allows nothing, and
    /// so does an open zone there.
    #[test]
    fn every_server_gets_every_profiles_rules_and_one_the_config_lacks_none() {
        let now = settings(&format!("{BOX}{TWO}{RULE}"));
        let forms = for_servers(&now);
        for remote in [None, Some("box")] {
            let of = forms.of(remote);
            let counts: Vec<(&str, usize)> = of.profiles.iter().map(|(name, form)| (name.as_str(), form.profile.rules().len())).collect();
            assert_eq!(counts, [("Claude", 0), ("Codex", 1)], "{remote:?}");
            assert_eq!((of.of("codex"), of.of("Codex").host.as_str()), (&now.rules_form("Codex", remote), remote.unwrap_or("local")));
        }
        let elsewhere = forms.of(Some("old"));
        for name in ["Claude", "Codex", "Gone"] {
            assert!(is_broken(&elsewhere.of(name).profile) && elsewhere.of(name).host == "old", "{name}");
        }
        let old = Host::Remote {
            name: crate::config::RemoteName::new("old").expect("a name"),
            target: now.config.remotes.values().next().expect("the box").target.clone(),
        };
        assert_eq!(form_for(&now, "Codex", &old), *elsewhere.of("Codex"), "as its zone gives it");
        assert!(is_broken(&form_of(&now, &now.config.profiles[1], &old).profile));
    }

    /// A profile that went leaves its sessions a broken list, and so does a
    /// config that can't be read any more, for both.
    #[test]
    fn what_isnt_known_any_more_is_sent_as_broken() {
        let one = settings("[[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude\"\n");
        let forms = for_servers(&one).local;
        assert!(forms.of("Claude").is_none());
        assert!(!is_broken(&forms.of("Codex").global) && is_broken(&forms.of("Codex").profile));
        let report = ConfigReport { error: Some("bad".into()), ..ConfigReport::default() };
        let bad = Settings::new(Config::default(), report, Vec::new(), "/home/u/.config/brindle/config.toml".into())
            .with_state_dir(Some("/home/u/.local/state/brindle".into()));
        let forms = for_servers(&bad).local;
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
            assert!(is_broken(&for_servers(&settings).local.of(name).profile), "{name}");
        }
    }

    /// Only a session on this machine is told where Brindle's files are.
    #[test]
    fn a_form_says_its_host_and_brindles_own_places() {
        let settings = settings(&format!("{BOX}{TWO}"));
        let here = form_for(&settings, "claude", &Host::Local);
        assert_eq!((here.host.as_str(), &here.own[..]), ("local", &["/home/u/.config/brindle".to_owned(), "/home/u/.local/state/brindle".to_owned()][..]));
        let there = settings.rules_form("Claude", Some("box"));
        assert_eq!((there.host.as_str(), there.own.len()), ("box", 0));
        assert!(here.is_none() && there.is_none());
    }
}
