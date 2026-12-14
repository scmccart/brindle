//! The option values agent profiles remember (OpenSpec change
//! `agents-option-memory`, design decisions 5, 7 and 8): per profile, the
//! values the person last chose in its conversations, kept in
//! `agent-options.toml` beside `session.toml`.
//!
//! Pure (`fcis R1`–`R3`): [`Remembered`] records, forgets, renames and
//! answers, and [`Remembered::parse`] and [`Remembered::to_text`] are the
//! file's text in and out. The shell (`main.rs`, `session.rs`, the agent
//! zone, the workspace) reads and writes the file, holds the values as a
//! global and decides when to record.
//!
//! The file is shared across Brindle versions and with later changes
//! (`agents-option-restore-fresh`'s `[[conversations]]`): every top-level
//! item other than `version` and `profiles` is kept as read and written
//! back unchanged (`process R15`), which is why the file is read with
//! `toml_edit`, keeping its text, rather than into a struct.

use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use crate::config::{OptionSetting, check_option_entry};

/// The file's format version; a later one is left alone
/// ([`AgentOptionsLoad::Newer`]). A new top-level table needs no bump: only
/// a change an older reader would misread does.
pub const VERSION: u32 = 1;
/// How many values a profile keeps: as many as one start can send.
pub const MAX_VALUES: usize = brindle_remote_protocol::client::MAX_STARTING_OPTIONS;
/// How many profiles are kept.
pub const MAX_PROFILES: usize = 64;
/// The file's name, beside `session.toml`.
pub const FILE_NAME: &str = "agent-options.toml";

/// One remembered value: the key a profile's `options` would write for the
/// option, and the value, checked as a profile's entry is
/// ([`check_option_entry`]), so it is never one the server would refuse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberedValue {
    pub key: String,
    pub value: OptionSetting,
}

impl RememberedValue {
    /// The value, when it can be sent as a starting value.
    pub fn checked(key: impl Into<String>, value: OptionSetting) -> Option<Self> {
        let key = key.into();
        check_option_entry(&key, &value).is_none().then_some(Self { key, value })
    }
}

/// One profile's values, least recently chosen first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProfileValues {
    name: String,
    values: Vec<RememberedValue>,
}

/// The remembered values of every profile, and the rest of the file as
/// read.
#[derive(Debug, Clone)]
pub struct Remembered {
    /// Most recently written profile first.
    profiles: Vec<ProfileValues>,
    /// The file as read, whose items other than `version` and `profiles`
    /// are written back as they are.
    document: DocumentMut,
}

impl Default for Remembered {
    fn default() -> Self {
        Self { profiles: Vec::new(), document: DocumentMut::new() }
    }
}

impl PartialEq for Remembered {
    fn eq(&self, other: &Self) -> bool {
        self.profiles == other.profiles && self.document.to_string() == other.document.to_string()
    }
}

/// What reading the file found; its text is what the log says.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentOptionsLoad {
    /// The values, with an entry that didn't read left out.
    Read(Remembered),
    /// Text that isn't an agent options file.
    Bad(String),
    /// A file of a later version: left unread and never written over.
    Newer(u32),
}

impl Remembered {
    /// The person chose `value` in a zone of profile `profile`, and the
    /// agent showed it current: it becomes the profile's most recent value,
    /// one with the same key (ASCII case ignored) replaced, the least
    /// recently chosen dropped past [`MAX_VALUES`], and the profile goes
    /// first, the least recently written dropped past [`MAX_PROFILES`].
    /// True when anything changed, so it is worth saving.
    pub fn remember(&mut self, profile: &str, value: RememberedValue) -> bool {
        if profile.is_empty() || check_option_entry(&value.key, &value.value).is_some() {
            return false;
        }
        let before = self.profiles.clone();
        let mut entry = match self.position(profile) {
            Some(at) => self.profiles.remove(at),
            None => ProfileValues { name: profile.to_string(), values: Vec::new() },
        };
        entry.values.retain(|known| !known.key.eq_ignore_ascii_case(&value.key));
        entry.values.push(value);
        let over = entry.values.len().saturating_sub(MAX_VALUES);
        entry.values.drain(..over);
        self.profiles.insert(0, entry);
        self.profiles.truncate(MAX_PROFILES);
        self.profiles != before
    }

    /// Forgets profile `profile`'s values. True when it had any.
    pub fn forget(&mut self, profile: &str) -> bool {
        match self.position(profile) {
            Some(at) => {
                self.profiles.remove(at);
                true
            }
            None => false,
        }
    }

    /// Profile `old` was renamed `new` in the settings dialog: its values
    /// go with it, in its place, over any `new` had. True when anything
    /// changed.
    pub fn rename(&mut self, old: &str, new: &str) -> bool {
        let Some(at) = self.position(old) else { return false };
        if self.profiles[at].name == new {
            return false;
        }
        self.profiles[at].name = new.to_string();
        let stale = self
            .profiles
            .iter()
            .enumerate()
            .position(|(ix, entry)| ix != at && entry.name.eq_ignore_ascii_case(new));
        if let Some(stale) = stale {
            self.profiles.remove(stale);
        }
        true
    }

    /// Profile `profile`'s values, least recently chosen first.
    pub fn for_profile(&self, profile: &str) -> &[RememberedValue] {
        self.position(profile).map_or(&[], |at| self.profiles[at].values.as_slice())
    }

    fn position(&self, profile: &str) -> Option<usize> {
        self.profiles.iter().position(|entry| entry.name.eq_ignore_ascii_case(profile))
    }

    /// Reads the file's text. A profile without a name, a second profile
    /// of one name (ASCII case ignored), and a value that isn't text or
    /// `true`/`false` or that the entry check refuses are left out, the
    /// rest kept.
    pub fn parse(text: &str) -> AgentOptionsLoad {
        let document: DocumentMut = match text.parse() {
            Ok(document) => document,
            Err(error) => return AgentOptionsLoad::Bad(format!("not a valid agent options file: {}", error.message())),
        };
        match document.get("version").map(|item| item.as_integer()) {
            Some(Some(version)) if version == i64::from(VERSION) => {}
            Some(Some(later)) if later > i64::from(VERSION) => {
                return AgentOptionsLoad::Newer(u32::try_from(later).unwrap_or(u32::MAX));
            }
            Some(Some(other)) => {
                return AgentOptionsLoad::Bad(format!("unknown format version {other} (this Brindle reads {VERSION})"));
            }
            Some(None) => return AgentOptionsLoad::Bad("the format version isn't a number".into()),
            None => return AgentOptionsLoad::Bad("no format version".into()),
        }
        let mut read = Remembered { profiles: Vec::new(), document: document.clone() };
        let tables = match document.get("profiles") {
            None => return AgentOptionsLoad::Read(read),
            Some(item) => match item.as_array_of_tables() {
                Some(tables) => tables,
                None => return AgentOptionsLoad::Bad("profiles isn't a list of tables".into()),
            },
        };
        for table in tables.iter() {
            let Some(name) = table.get("name").and_then(Item::as_str).filter(|name| !name.is_empty()) else {
                continue;
            };
            if read.position(name).is_some() {
                continue;
            }
            let mut values = Vec::new();
            if let Some(options) = table.get("options").and_then(Item::as_table_like) {
                for (key, item) in options.iter() {
                    let setting = match (item.as_str(), item.as_bool()) {
                        (Some(text), _) => OptionSetting::Text(text.to_string()),
                        (None, Some(on)) => OptionSetting::Flag(on),
                        (None, None) => continue,
                    };
                    let Some(value) = RememberedValue::checked(key, setting) else { continue };
                    values.retain(|known: &RememberedValue| !known.key.eq_ignore_ascii_case(key));
                    values.push(value);
                }
            }
            let over = values.len().saturating_sub(MAX_VALUES);
            values.drain(..over);
            if !values.is_empty() {
                read.profiles.push(ProfileValues { name: name.to_string(), values });
            }
        }
        read.profiles.truncate(MAX_PROFILES);
        AgentOptionsLoad::Read(read)
    }

    /// The file's text: the document as read, with `version` and
    /// `profiles` written from these values and every other item as it
    /// was.
    pub fn to_text(&self) -> String {
        let mut document = self.document.clone();
        if document.get("version").and_then(Item::as_integer) != Some(i64::from(VERSION)) {
            document.insert("version", toml_edit::value(i64::from(VERSION)));
        }
        let mut tables = ArrayOfTables::new();
        for entry in &self.profiles {
            let mut table = Table::new();
            table.insert("name", toml_edit::value(entry.name.as_str()));
            let mut options = InlineTable::new();
            for remembered in &entry.values {
                let value = match &remembered.value {
                    OptionSetting::Text(text) => Value::from(text.as_str()),
                    OptionSetting::Flag(on) => Value::from(*on),
                };
                options.insert(&remembered.key, value);
            }
            table.insert("options", Item::Value(Value::InlineTable(options)));
            tables.push(table);
        }
        document.insert("profiles", Item::ArrayOfTables(tables));
        document.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(key: &str, value: &str) -> RememberedValue {
        RememberedValue { key: key.into(), value: OptionSetting::Text(value.into()) }
    }

    fn flag(key: &str, on: bool) -> RememberedValue {
        RememberedValue { key: key.into(), value: OptionSetting::Flag(on) }
    }

    fn read(text: &str) -> Remembered {
        match Remembered::parse(text) {
            AgentOptionsLoad::Read(read) => read,
            other => panic!("not read: {other:?}"),
        }
    }

    #[test]
    fn a_value_is_remembered_most_recent_last_and_a_key_replaced_ignoring_case() {
        let mut remembered = Remembered::default();
        assert!(remembered.remember("Claude", text("model", "opus")));
        assert!(remembered.remember("Claude", text("mode", "plan")));
        assert_eq!(remembered.for_profile("Claude"), [text("model", "opus"), text("mode", "plan")]);
        assert!(remembered.remember("claude", text("Model", "sonnet")), "the profile and key ignore case");
        assert_eq!(remembered.for_profile("CLAUDE"), [text("mode", "plan"), text("Model", "sonnet")]);
        assert!(!remembered.remember("Claude", text("Model", "sonnet")), "already the most recent");
        assert!(remembered.for_profile("Codex").is_empty());
    }

    #[test]
    fn a_value_the_entry_check_refuses_is_never_remembered() {
        let mut remembered = Remembered::default();
        assert!(!remembered.remember("Claude", text("", "x")));
        assert!(!remembered.remember("Claude", text("model", &"x".repeat(2000))));
        assert!(!remembered.remember("Claude", text("model", "a\nb")));
        assert!(!remembered.remember("", text("model", "opus")));
        assert_eq!(remembered, Remembered::default());
    }

    #[test]
    fn a_profile_keeps_its_most_recent_values() {
        let mut remembered = Remembered::default();
        for n in 0..MAX_VALUES + 3 {
            remembered.remember("Claude", text(&format!("k{n}"), "v"));
        }
        let values = remembered.for_profile("Claude");
        assert_eq!(values.len(), MAX_VALUES);
        assert_eq!(values[0].key, "k3", "the least recently chosen went");
        assert_eq!(values[MAX_VALUES - 1].key, format!("k{}", MAX_VALUES + 2));
    }

    #[test]
    fn the_least_recently_written_profiles_go() {
        let mut remembered = Remembered::default();
        for n in 0..MAX_PROFILES + 2 {
            remembered.remember(&format!("p{n}"), text("model", "opus"));
        }
        remembered.remember("p0", text("model", "sonnet"));
        assert!(remembered.for_profile("p1").is_empty() && remembered.for_profile("p2").is_empty());
        assert_eq!(remembered.for_profile("p0"), [text("model", "sonnet")], "written again: first");
        assert_eq!(remembered.for_profile("p3").len(), 1);
        assert_eq!(remembered.profiles.len(), MAX_PROFILES);
    }

    #[test]
    fn forgetting_and_renaming() {
        let mut remembered = Remembered::default();
        remembered.remember("Claude", text("model", "opus"));
        remembered.remember("Claude Code", text("model", "haiku"));
        assert!(remembered.rename("claude", "Claude Code"), "case ignored");
        assert_eq!(remembered.for_profile("Claude Code"), [text("model", "opus")], "over the new name's");
        assert!(remembered.for_profile("Claude").is_empty());
        assert_eq!(remembered.profiles.len(), 1);
        assert!(!remembered.rename("Gone", "Other"));
        assert!(!remembered.rename("Claude Code", "Claude Code"));
        assert!(remembered.rename("Claude Code", "claude code"), "a change of case is a rename");
        assert!(remembered.forget("CLAUDE CODE"));
        assert!(!remembered.forget("Claude Code"), "nothing left");
        assert!(remembered.for_profile("Claude Code").is_empty());
    }

    #[test]
    fn the_values_round_trip_through_the_file() {
        let mut remembered = Remembered::default();
        remembered.remember("Claude", text("model", "opus"));
        remembered.remember("Claude", flag("fast", true));
        remembered.remember("Codex", text("thought_level", "high"));
        let written = remembered.to_text();
        assert_eq!(
            written,
            "version = 1\n\n[[profiles]]\nname = \"Codex\"\noptions = { thought_level = \"high\" }\n\n\
             [[profiles]]\nname = \"Claude\"\noptions = { model = \"opus\", fast = true }\n"
        );
        let again = read(&written);
        assert_eq!(again.for_profile("Claude"), [text("model", "opus"), flag("fast", true)]);
        assert_eq!(again.for_profile("Codex"), [text("thought_level", "high")]);
        assert_eq!(again.to_text(), written);
        assert_eq!(Remembered::default().to_text(), "version = 1\n");
    }

    /// Another version's or a later change's tables are written back as
    /// they were read (`process R15`).
    #[test]
    fn unknown_tables_are_kept_byte_for_byte_through_a_write() {
        let conversations = "[[conversations]]\n# kept\nid = \"s1\"  \noptions = {mode=\"plan\"}\n";
        let file = format!(
            "version = 1\nnote = 'left'\n\n[[profiles]]\nname = \"Claude\"\noptions = {{ model = \"opus\" }}\n\n{conversations}"
        );
        let mut remembered = read(&file);
        remembered.remember("Claude", text("mode", "plan"));
        let written = remembered.to_text();
        assert!(written.contains(conversations), "{written}");
        assert!(written.contains("note = 'left'\n"), "{written}");
        assert!(written.contains("options = { model = \"opus\", mode = \"plan\" }"), "{written}");
        assert_eq!(read(&written).to_text(), written);
    }

    #[test]
    fn a_newer_version_is_left_alone_and_a_bad_file_says_why() {
        assert_eq!(Remembered::parse("version = 2\n[[profiles]]\nname = 1\n"), AgentOptionsLoad::Newer(2));
        let bad = |text: &str| match Remembered::parse(text) {
            AgentOptionsLoad::Bad(why) => why,
            other => panic!("not bad: {other:?}"),
        };
        assert!(bad("garbage = [").starts_with("not a valid agent options file"));
        assert_eq!(bad("[[profiles]]\nname = \"Claude\"\n"), "no format version");
        assert_eq!(bad("version = \"1\"\n"), "the format version isn't a number");
        assert_eq!(bad("version = 0\n"), "unknown format version 0 (this Brindle reads 1)");
        assert_eq!(bad("version = 1\nprofiles = 3\n"), "profiles isn't a list of tables");
        assert_eq!(read("version = 1\n"), Remembered { profiles: Vec::new(), document: "version = 1\n".parse().unwrap() });
    }

    #[test]
    fn an_entry_that_cant_be_read_is_left_out() {
        let long = "x".repeat(2000);
        let file = format!(
            "version = 1\n\n[[profiles]]\noptions = {{ model = \"opus\" }}\n\n\
             [[profiles]]\nname = \"Claude\"\noptions = {{ model = \"opus\", effort = 3, \"\" = \"x\", mode = \"{long}\", fast = false }}\n\n\
             [[profiles]]\nname = \"claude\"\noptions = {{ model = \"haiku\" }}\n\n\
             [[profiles]]\nname = \"Codex\"\noptions = \"none\"\n"
        );
        let remembered = read(&file);
        assert_eq!(remembered.for_profile("Claude"), [text("model", "opus"), flag("fast", false)]);
        assert!(remembered.for_profile("Codex").is_empty(), "options that aren't a table: none");
        assert_eq!(remembered.profiles.len(), 1, "no name, a second Claude, and no values, left out");
    }

    #[test]
    fn a_file_over_the_bounds_is_read_within_them() {
        let options: Vec<String> = (0..MAX_VALUES + 2).map(|n| format!("k{n} = \"v\"")).collect();
        let mut file = format!("version = 1\n\n[[profiles]]\nname = \"Claude\"\noptions = {{ {} }}\n", options.join(", "));
        for n in 0..MAX_PROFILES {
            file.push_str(&format!("\n[[profiles]]\nname = \"p{n}\"\noptions = {{ model = \"opus\" }}\n"));
        }
        let remembered = read(&file);
        assert_eq!(remembered.for_profile("Claude").len(), MAX_VALUES);
        assert_eq!(remembered.for_profile("Claude")[0].key, "k2", "the most recent kept");
        assert_eq!(remembered.profiles.len(), MAX_PROFILES);
    }
}
