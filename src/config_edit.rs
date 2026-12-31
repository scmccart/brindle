//! Edits to `config.toml` made from inside Brindle (the settings dialog).
//!
//! Every edit works on a `toml_edit` document, so the user's comments,
//! ordering and formatting survive; only the keys an edit concerns change.

use std::collections::BTreeMap;
use std::path::Path;

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use crate::config::{Config, DEFAULT_CONFIG, OptionSetting, Profile, ProfileKind, Remote, RemoteRef, RemoteTarget, RightClick, write_replacing};
use crate::permission_rules::RuleList;
use crate::theme::{BUILTIN_THEMES, Theme};
use brindle_remote_protocol::client::{RuleDecision, RuleForm};

pub fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| format!("the config file is not valid TOML; fix it first.\n{e}"))
}

/// Reads the config at `path` (the default config if it doesn't exist),
/// applies `edit` and writes it back in one step, giving what `edit` gave.
/// Nothing is written if the file isn't valid TOML or `edit` fails.
pub fn save<T>(path: &Path, edit: impl FnOnce(&mut DocumentMut) -> Result<T, String>) -> Result<T, String> {
    // Write through symlinks (dotfile managers) rather than replacing them.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("reading {}: {e}", path.display())),
    };
    let (text, out) = edited(text.as_deref(), edit)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    write_replacing(&path, &text).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(out)
}

/// What [`save`] writes: `text` (the default config when there is no
/// file) with `edit` applied, and what `edit` gave. Refused, as `save` is,
/// when the text isn't valid TOML or `edit` fails.
pub fn edited<T>(
    text: Option<&str>,
    edit: impl FnOnce(&mut DocumentMut) -> Result<T, String>,
) -> Result<(String, T), String> {
    let mut doc = parse(text.unwrap_or(DEFAULT_CONFIG))?;
    let out = edit(&mut doc)?;
    Ok((doc.to_string(), out))
}

/// The config file as the settings dialog read it: its text, `None` when
/// there is no file, or why it couldn't be read (`reading <path>: <cause>`).
/// Each section reads a missing file its own way: the theme and profile
/// lists as an empty file, the Fonts section as the default config, which
/// is what a write starts from.
pub type FileText = Result<Option<String>, String>;

/// Reads the config file at `path` for the settings dialog.
pub fn read_text(path: &Path) -> FileText {
    text_from(path, std::fs::read_to_string(path))
}

/// [`read_text`] for what reading `path` gave.
pub fn text_from(path: &Path, read: std::io::Result<String>) -> FileText {
    match read {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

/// A change to the config file the settings dialog asks for. Its sections
/// decide what to write and return one; the view writes it with [`save`]
/// and [`ConfigEdit::apply`].
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one edit at a time, made and written in one handler; boxing the profile adds an indirection for nothing"
)]
pub enum ConfigEdit {
    /// The top-level `theme`.
    SetGlobalTheme { name: String },
    /// `[themes.<name>]`, renamed from `original` (and every reference to
    /// it) first when that is another name.
    SaveTheme { original: Option<String>, name: String, theme: Theme },
    DeleteTheme { name: String },
    /// `[remotes.<name>]`, renamed from `original` (and every profile's
    /// `remote` naming it) first when that is another name.
    SaveRemote { original: Option<String>, name: String, remote: Remote },
    /// Removes `[remotes.<name>]`; refused while a profile names it.
    DeleteRemote { name: String },
    /// The profile at `at`, or a new one last, with the default changed.
    /// `opened` is the profile as the editor read it (`None` for a new
    /// one): a save writes only the settings that differ from it.
    SaveProfile { at: Option<ProfileRef>, opened: Option<Profile>, profile: Profile, default: DefaultChange },
    /// The profile at `at`, listed as `name`.
    DeleteProfile { at: ProfileRef, name: String },
    /// The profile at `at` one place up or down.
    MoveProfile { at: ProfileRef, up: bool },
    /// The Fonts section's changed fields, in this order.
    SetFonts(Vec<FontChange>),
    /// The Clipboard section's changed settings, in this order.
    SetClipboard(Vec<ClipboardChange>),
    /// One name's Global switch in the Secrets section (OpenSpec change
    /// `secrets-editors-and-global-switch`): the top-level `global_secrets`
    /// lists `name` or doesn't, the rest of the list and the file's comments
    /// kept. A remote's and a profile's `secrets` are written with the rest
    /// of their own tables ([`ConfigEdit::SaveRemote`], [`ConfigEdit::SaveProfile`]).
    SetGlobalSecret { name: String, on: bool },
    /// One permission rule, last in a list (OpenSpec change
    /// `agents-permission-rules`): [`add_rule`].
    AddRule { list: RulesOf, rule: NewRule },
}

/// The list that a new permission rule goes in.
#[derive(Clone, Debug, PartialEq)]
pub enum RulesOf {
    /// `[[agent.rules]]`.
    EveryAgent,
    /// An agent profile's `[[profiles.rules]]`.
    Profile(ProfileRef),
}

/// The agent profile named `name` as [`ConfigEdit::AddRule`] takes it: the
/// first in the file, whatever the case of its letters. A name that several
/// agent profiles have is [`add_rule`]'s to refuse.
pub fn agent_profile_ref(doc: &DocumentMut, name: &str) -> Result<ProfileRef, String> {
    let read = profiles(doc).map_err(|shape| shape.describe(Path::new("the config file")))?;
    let found = read.iter().enumerate().find(|(_, (own, read))| {
        own.as_deref().is_some_and(|own| own.eq_ignore_ascii_case(name)) && read.as_ref().is_ok_and(|profile| profile.kind() == ProfileKind::Agent)
    });
    let Some((index, (name, _))) = found else { return Err(format!("The config has no agent profile named {name:?}.")) };
    Ok(ProfileRef { index, name: name.clone() })
}

/// A permission rule that isn't in the file yet, so it has no number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRule {
    pub name: Option<String>,
    pub decision: RuleDecision,
    pub when: String,
}

/// What saving a profile does to `default_profile`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultChange {
    Keep,
    /// The profile was renamed: a `default_profile` naming `old` names
    /// `new`.
    Rename { old: String, new: String },
    /// The profile is made the default.
    Set(String),
}

/// A Fonts field written by Apply.
#[derive(Clone, Debug, PartialEq)]
pub enum FontChange {
    /// `[font].family`: the family first, or `None` for Brindle's list.
    TerminalFamily(Option<String>),
    /// `[font].size`.
    Size(f32),
    /// `[font].line_height`.
    LineHeight(f32),
    /// `[ui_font].family`: the family first, or `None` for Brindle's list.
    UiFamily(Option<String>),
}

/// A Clipboard setting written by Apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardChange {
    /// The top-level `copy_on_select`.
    CopyOnSelect(bool),
    /// The top-level `right_click`, written as its word (`"paste"`, `"none"`).
    RightClick(RightClick),
}

/// What applying an edit gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Done,
    /// A moved profile's new position.
    MovedTo(usize),
}

impl ConfigEdit {
    /// Makes the edit in `doc`, through the functions below.
    pub fn apply(&self, doc: &mut DocumentMut) -> Result<Applied, String> {
        match self {
            ConfigEdit::SetGlobalTheme { name } => set_global_theme(doc, name),
            ConfigEdit::SaveTheme { original, name, theme } => {
                if let Some(old) = original.as_deref().filter(|old| old != name) {
                    rename_theme(doc, old, name)?;
                }
                upsert_theme(doc, name, theme);
            }
            ConfigEdit::DeleteTheme { name } => delete_theme(doc, name)?,
            ConfigEdit::SaveRemote { original, name, remote } => {
                if let Some(old) = original.as_deref().filter(|old| old != name) {
                    rename_remote(doc, old, name)?;
                }
                upsert_remote(doc, name, remote);
            }
            ConfigEdit::DeleteRemote { name } => delete_remote(doc, name)?,
            ConfigEdit::SaveProfile { at, opened, profile, default } => {
                upsert_profile(doc, at.as_ref(), opened.as_ref(), profile)?;
                match default {
                    DefaultChange::Keep => {}
                    DefaultChange::Rename { old, new } => rename_default_profile(doc, old, new),
                    DefaultChange::Set(name) => set_default_profile(doc, name),
                }
            }
            ConfigEdit::DeleteProfile { at, name } => delete_profile(doc, at, name)?,
            ConfigEdit::MoveProfile { at, up } => return move_profile(doc, at, *up).map(Applied::MovedTo),
            ConfigEdit::SetFonts(changes) => {
                for change in changes {
                    match change {
                        FontChange::TerminalFamily(family) => set_font_family(doc, FONT_TABLE, family.as_deref()),
                        FontChange::Size(size) => set_font_number(doc, "size", *size),
                        FontChange::LineHeight(height) => set_font_number(doc, "line_height", *height),
                        FontChange::UiFamily(family) => set_font_family(doc, UI_FONT_TABLE, family.as_deref()),
                    }
                }
            }
            ConfigEdit::SetClipboard(changes) => {
                for change in changes {
                    set_clipboard(doc, *change);
                }
            }
            ConfigEdit::SetGlobalSecret { name, on } => set_global_secret(doc, name, *on),
            ConfigEdit::AddRule { list, rule } => add_rule(doc, list, rule)?,
        }
        Ok(Applied::Done)
    }
}

/// Whether `key`'s line holds a comment: above the key, after its value, or
/// inside its array.
fn has_comment(table: &dyn TableLike, key: &str) -> bool {
    let commented = |text: Option<&str>| text.is_some_and(|text| text.contains('#'));
    let above = table.key(key).and_then(|key| key.leaf_decor().prefix().and_then(|p| p.as_str()));
    let value = table.get(key).and_then(Item::as_value);
    let after = value.and_then(|value| value.decor().suffix().and_then(|s| s.as_str()));
    let inside = value.and_then(Value::as_array).and_then(|array| array.trailing().as_str());
    [above, after, inside].into_iter().any(commented)
}

/// Lists `name` in the top-level `global_secrets`, or takes it out: the other
/// entries keep their places and comments. A list left empty goes, as a
/// table of secrets does.
pub fn set_global_secret(doc: &mut DocumentMut, name: &str, on: bool) {
    let root = doc.as_table_mut();
    let Some(array) = root.get_mut("global_secrets").and_then(Item::as_value_mut).and_then(Value::as_array_mut) else {
        if on {
            let mut list = Array::new();
            list.push(name);
            set_value(root, "global_secrets", Value::Array(list));
        }
        return;
    };
    let listed = array.iter().any(|entry| entry.as_str() == Some(name));
    match (on, listed) {
        (true, false) => {
            // A comment after the last entry's comma stays with it: the new
            // entry goes on the line below.
            let comment = array.trailing().as_str().filter(|text| text.contains('#')).map(str::to_string);
            let mut entry = Value::from(name);
            if let Some(comment) = comment {
                entry.decor_mut().set_prefix(format!("{comment}  "));
                array.set_trailing("\n");
            }
            array.push_formatted(entry);
        }
        (false, true) => {
            array.retain(|entry| entry.as_str() != Some(name));
            // A list left empty goes, unless a comment is on it: the empty
            // list keeps the comment where the person put it.
            if array.is_empty() && !has_comment(root, "global_secrets") {
                root.remove("global_secrets");
            }
        }
        (true, true) | (false, false) => {}
    }
}

/// Sets the top-level `theme`.
pub fn set_global_theme(doc: &mut DocumentMut, name: &str) {
    set_value(doc.as_table_mut(), "theme", Value::from(name));
}

/// Writes `[themes.<name>]` with every color of `theme`. An existing table
/// keeps its place and comments.
pub fn upsert_theme(doc: &mut DocumentMut, name: &str, theme: &Theme) {
    if !themes_table_mut(doc).get(name).is_some_and(|i| i.is_table_like()) {
        let new = new_table(doc, "themes");
        themes_table_mut(doc).insert(name, Item::Table(new));
    }
    let themes = themes_table_mut(doc);
    let table = themes.get_mut(name).and_then(|i| i.as_table_like_mut()).expect("theme table");
    let color = |c: crate::theme::Color| Value::from(c.to_string());
    set_value(table, "foreground", color(theme.foreground));
    set_value(table, "background", color(theme.background));
    set_value(table, "cursor", color(theme.cursor));
    set_value(table, "cursor_text", color(theme.cursor_text.unwrap_or(theme.background)));
    set_value(table, "selection_background", color(theme.selection_background));
    match theme.selection_foreground {
        Some(c) => set_value(table, "selection_foreground", color(c)),
        None => _ = table.remove("selection_foreground"),
    }
    set_value(table, "accent", color(theme.accent()));
    let (match_bg, match_fg) = theme.search_match();
    let (focused_bg, focused_fg) = theme.search_focused_match();
    set_value(table, "search_match_background", color(match_bg));
    set_value(table, "search_match_foreground", color(match_fg));
    set_value(table, "search_focused_match_background", color(focused_bg));
    set_value(table, "search_focused_match_foreground", color(focused_fg));
    let mut ansi = Array::new();
    for (ix, c) in theme.ansi.iter().enumerate() {
        let mut v = color(*c);
        // Normal colors on the first line, bright ones on the second.
        let prefix = match ix {
            0 => "",
            8 => "\n         ",
            _ => " ",
        };
        v.decor_mut().set_prefix(prefix);
        ansi.push_formatted(v);
    }
    set_value(table, "ansi", Value::Array(ansi));
}

/// Renames `[themes.<old>]` and every reference to it (the global `theme`
/// and profiles' `theme`).
pub fn rename_theme(doc: &mut DocumentMut, old: &str, new: &str) -> Result<(), String> {
    let themes = themes_table_mut(doc);
    if themes.contains_key(new) {
        return Err(format!("a theme named {new:?} already exists"));
    }
    let Some(item) = themes.remove(old) else {
        return Err(format!("no custom theme named {old:?}"));
    };
    themes.insert(new, item);
    for_each_reference_slot(doc, |table, _| {
        if table.get("theme").and_then(|i| i.as_str()) == Some(old) {
            set_value(table, "theme", Value::from(new));
        }
    });
    Ok(())
}

/// Removes `[themes.<name>]`, refusing while anything refers to it.
pub fn delete_theme(doc: &mut DocumentMut, name: &str) -> Result<(), String> {
    let refs = theme_references(doc, name);
    if !refs.is_empty() {
        return Err(format!("{name:?} is in use by {}", refs.join(", ")));
    }
    match themes_table_mut(doc).remove(name) {
        Some(_) => Ok(()),
        None => Err(format!("no custom theme named {name:?}")),
    }
}

/// What refers to the theme `name`: "the global theme" and/or "profile X".
pub fn theme_references(doc: &mut DocumentMut, name: &str) -> Vec<String> {
    let mut refs = Vec::new();
    for_each_reference_slot(doc, |table, what| {
        if table.get("theme").and_then(|i| i.as_str()) == Some(name) {
            refs.push(what);
        }
    });
    refs
}

/// Each custom theme by name, with the error of one that can't be read.
pub type CustomThemes = Vec<(String, Result<Theme, String>)>;

/// The `[themes.*]` tables, each read on its own so one bad theme (or an
/// error elsewhere in the file) doesn't hide the others. Sorted by name.
///
/// A missing `themes` key is no themes; one that isn't a table is a
/// [`Shape`] error, as is a document the plain parser refuses.
pub fn custom_themes(doc: &DocumentMut) -> Result<CustomThemes, Shape> {
    let root = root_table(doc)?;
    let themes = match root.get("themes") {
        None => return Ok(Vec::new()),
        Some(toml::Value::Table(themes)) => themes,
        Some(_) => return Err(Shape::NotATable("themes")),
    };
    // toml::Table is a BTreeMap by default, so this is already sorted.
    Ok(themes
        .iter()
        .map(|(name, value)| (name.clone(), value.clone().try_into::<Theme>().map_err(|e| e.message().to_string())))
        .collect())
}

/// Why a section of the config file can't be read as the settings dialog
/// needs: the file's own shape isn't what the section edits.
#[derive(Debug, PartialEq, Eq)]
pub enum Shape {
    /// The plain TOML parser refuses the document.
    Unparsable(String),
    /// The named key is set, but not to a table.
    NotATable(&'static str),
    /// The named key is set, but not to an array.
    NotAnArray(&'static str),
}

impl Shape {
    /// The message for a section that read the file at `path`.
    pub fn describe(&self, path: &Path) -> String {
        match self {
            Self::Unparsable(why) => format!("{} isn't valid TOML: {why}", path.display()),
            Self::NotATable(key) => format!("{key} in {} is not a table", path.display()),
            Self::NotAnArray(key) => format!("{key} in {} is not an array", path.display()),
        }
    }
}

fn root_table(doc: &DocumentMut) -> Result<toml::Table, Shape> {
    toml::from_str::<toml::Table>(&doc.to_string()).map_err(|e| Shape::Unparsable(e.message().to_string()))
}

/// The config file at `path`, read as `text`, as a document for a section
/// of the settings dialog. A file that doesn't exist reads as an empty one,
/// as `Config::load` treats it; any other failure is a message naming what
/// was being done, the file and the cause.
pub fn document_in(path: &Path, text: &FileText) -> Result<DocumentMut, String> {
    match text {
        Ok(Some(text)) => text.parse::<DocumentMut>().map_err(|e| Shape::Unparsable(e.to_string()).describe(path)),
        Ok(None) => Ok(DocumentMut::new()),
        Err(e) => Err(e.clone()),
    }
}

/// Checks a custom theme name. `others` are the other custom themes' names.
/// Returns the trimmed name.
pub fn validate_theme_name<'a>(name: &str, others: impl IntoIterator<Item = &'a str>) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The name can't be empty".into());
    }
    if BUILTIN_THEMES.contains(&name) {
        return Err(format!("{name:?} is a built-in theme"));
    }
    if others.into_iter().any(|o| o == name) {
        return Err(format!("A theme named {name:?} already exists"));
    }
    Ok(name.to_string())
}

/// A name for a copy of `base` that isn't in `taken`: `base-custom`, then
/// `base-custom-2`, …
pub fn unused_name<'a>(base: &str, taken: impl IntoIterator<Item = &'a str> + Clone) -> String {
    let stem = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    let stem = stem.strip_suffix("-custom").unwrap_or(base);
    let free = |n: &str| !BUILTIN_THEMES.contains(&n) && !taken.clone().into_iter().any(|t| t == n);
    let first = format!("{stem}-custom");
    if free(&first) {
        return first;
    }
    (2..).map(|n| format!("{stem}-custom-{n}")).find(|n| free(n)).unwrap()
}

fn themes_table_mut(doc: &mut DocumentMut) -> &mut dyn TableLike {
    if !doc.get("themes").is_some_and(|i| i.is_table_like()) {
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert("themes", Item::Table(table));
    }
    doc["themes"].as_table_like_mut().expect("themes table")
}

// ---- profiles ---------------------------------------------------------------

/// Where a profile is in the file, as it was when the dialog read it: its
/// position in `profiles` and its `name` key (`None` when it has none, or
/// a blank one). Profiles have no ids, so every edit checks both before
/// writing.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileRef {
    pub index: usize,
    pub name: Option<String>,
}

/// The name used when the config defines no profiles (see `Config::normalized`).
pub const IMPLICIT_PROFILE: &str = "Shell";

/// Each profile entry's raw `name` key and the profile read from it, or
/// the error that made it unreadable.
pub type ProfileReads = Vec<(Option<String>, Result<Profile, String>)>;

/// The `profiles` entries in file order, each with its raw `name` key (for
/// a [`ProfileRef`]; `None` when it is missing, not a string or blank) and
/// read on its own, so one bad profile (or an error elsewhere in the file)
/// doesn't hide the others.
///
/// A missing `profiles` key is no profiles; one that isn't an array is a
/// [`Shape`] error, as is a document the plain parser refuses.
pub fn profiles(doc: &DocumentMut) -> Result<ProfileReads, Shape> {
    let root = root_table(doc)?;
    let entries = match root.get("profiles") {
        None => return Ok(Vec::new()),
        Some(toml::Value::Array(entries)) => entries,
        Some(_) => return Err(Shape::NotAnArray("profiles")),
    };
    Ok(entries
        .iter()
        .map(|v| {
            let name = named(v.get("name").and_then(|n| n.as_str()));
            (name, read_profile(v))
        })
        .collect())
}

/// Through its text: permission rules are read with their places in the file,
/// which a value has none of, so they would make the whole profile unreadable.
fn read_profile(value: &toml::Value) -> Result<Profile, String> {
    let text = toml::to_string(value).map_err(|e| e.to_string())?;
    toml::from_str::<Profile>(&text).map_err(|e| e.message().to_string())
}

/// A profile's `name` key as a [`ProfileRef`] holds it: a blank one is
/// none.
fn named(name: Option<&str>) -> Option<String> {
    name.filter(|name| !name.trim().is_empty()).map(str::to_string)
}

/// The `profiles` array in either form.
enum Profiles<'a> {
    Tables(&'a mut ArrayOfTables),
    Inline(&'a mut Array),
}

impl<'a> Profiles<'a> {
    fn len(&self) -> usize {
        match self {
            Profiles::Tables(a) => a.len(),
            Profiles::Inline(a) => a.len(),
        }
    }

    fn entry(self, ix: usize) -> Option<&'a mut dyn TableLike> {
        match self {
            Profiles::Tables(a) => a.get_mut(ix).map(|t| t as &mut dyn TableLike),
            Profiles::Inline(a) => a.get_mut(ix).and_then(|v| v.as_inline_table_mut()).map(|t| t as &mut dyn TableLike),
        }
    }
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enum: toml_edit::Item, of which only the two profile shapes count"
)]
fn profiles_mut(doc: &mut DocumentMut) -> Option<Profiles<'_>> {
    match doc.get_mut("profiles")? {
        Item::ArrayOfTables(a) => Some(Profiles::Tables(a)),
        Item::Value(Value::Array(a)) => Some(Profiles::Inline(a)),
        _ => None,
    }
}

fn profile_count(doc: &mut DocumentMut) -> usize {
    profiles_mut(doc).map_or(0, |p| p.len())
}

/// Why an edit of a profile was refused: the file no longer has it where
/// the dialog read it.
pub const PROFILES_CHANGED: &str = "The config file changed since the profiles were read; reopen the Profiles section.";

/// Why a save of a profile is refused: the table at its place has another
/// type than the profile the dialog read.
pub const PROFILE_TYPE_CHANGED: &str =
    "The profile's type changed in the config file since the profiles were read; reopen the Profiles section.";

/// The profile at `at`, after checking it is still the one the dialog read.
fn profile_at<'a>(doc: &'a mut DocumentMut, at: &ProfileRef) -> Result<&'a mut dyn TableLike, String> {
    let table = profiles_mut(doc).and_then(|p| p.entry(at.index)).ok_or(PROFILES_CHANGED)?;
    if named(table.get("name").and_then(|i| i.as_str())) != at.name {
        return Err(PROFILES_CHANGED.into());
    }
    Ok(table)
}

/// A config with no profiles gets the implicit "Shell" profile written out,
/// so it stays listed once another profile exists.
pub fn materialize_implicit(doc: &mut DocumentMut) {
    if profile_count(doc) > 0 {
        return;
    }
    let mut table = Table::new();
    table.insert("name", Item::Value(Value::from(IMPLICIT_PROFILE)));
    let mut array = ArrayOfTables::new();
    array.push(table);
    doc.insert("profiles", Item::ArrayOfTables(array));
}

/// Writes `profile` over the profile at `at`, or appends it when `at` is
/// `None`. Only the settings that differ from `opened` (what the editor
/// read) are written, so the rest of the table keeps its formatting and
/// comments; a new profile writes every non-blank setting. A table whose
/// `type` isn't the profile's is refused ([`PROFILE_TYPE_CHANGED`]).
pub fn upsert_profile(
    doc: &mut DocumentMut,
    at: Option<&ProfileRef>,
    opened: Option<&Profile>,
    profile: &Profile,
) -> Result<(), String> {
    materialize_implicit(doc);
    let table = match at {
        Some(at) => {
            let table = profile_at(doc, at)?;
            let kind = match table.get("type") {
                None => Some(ProfileKind::Terminal),
                Some(item) => match item.as_str() {
                    Some("terminal") => Some(ProfileKind::Terminal),
                    Some("agent") => Some(ProfileKind::Agent),
                    Some(_) | None => None,
                },
            };
            if kind != Some(profile.kind()) {
                return Err(PROFILE_TYPE_CHANGED.into());
            }
            table
        }
        None => {
            let new = new_table(doc, "profiles");
            let Some(mut profiles) = profiles_mut(doc) else { return Err("`profiles` is not an array".into()) };
            let ix = profiles.len();
            match &mut profiles {
                Profiles::Tables(a) => a.push(new),
                Profiles::Inline(a) => a.push(InlineTable::new()),
            }
            profiles.entry(ix).expect("new profile")
        }
    };
    write_profile(table, opened, profile);
    Ok(())
}

/// A new table of `kind` (`profiles`, `remotes`, or `themes`), which is written
/// below everything of the others of it, or at the end of the file: a table
/// with no place of its own is written after the last one that `toml_edit`
/// visits, which reads a profile's `[[profiles.rules]]` before its
/// `[profiles.env]`, whichever comes last in the file. What is below a new
/// profile's header would be the new profile's.
fn new_table(doc: &mut DocumentMut, kind: &str) -> Table {
    let last = doc.get(kind).and_then(last_position);
    table_after(doc, last)
}

/// A new table, which is written below the one at `place`, or at the end of the
/// file when there is none.
fn table_after(doc: &mut DocumentMut, place: Option<usize>) -> Table {
    let mut table = Table::new();
    let Some(last) = place.or_else(|| last_position(doc.as_item())) else { return table };
    table.set_position(last);
    // A comment at the end of the file is of what is above it, such as a rule
    // that was commented out.
    let trailing = doc.trailing().as_str().unwrap_or_default().to_owned();
    if trailing.contains('#') && last_position(doc.as_item()) == Some(last) {
        let end = if trailing.ends_with('\n') { "" } else { "\n" };
        table.decor_mut().set_prefix(format!("{trailing}{end}\n"));
        doc.set_trailing("");
    }
    table
}

/// The highest place in the file of a table in `item`, itself included.
fn last_position(item: &Item) -> Option<usize> {
    match item {
        Item::Table(table) => last_position_in(table),
        Item::ArrayOfTables(array) => array.iter().filter_map(last_position_in).max(),
        Item::None | Item::Value(_) => None,
    }
}

/// As [`last_position`], of `table` and what is in it.
fn last_position_in(table: &Table) -> Option<usize> {
    table.iter().filter_map(|(_, item)| last_position(item)).chain(table.position()).max()
}

// ---- permission rules --------------------------------------------------------

/// Why a rule isn't added to a profile: it isn't an agent's, whose rules the
/// config ignores.
pub const NOT_AN_AGENT: &str = "Only an agent profile has permission rules.";

/// Appends `rule` to `list` (OpenSpec change `agents-permission-rules`, design
/// decision 11), as a `[[…rules]]` table, or as an inline one where the file has
/// the list or what it is in inline. The rest of the file stays as it is.
///
/// Refused, with `doc` unchanged: a list that is broken now, naming the rule at
/// fault, since nothing would be allowed by the new one either; a rule that
/// can't be used, or that makes its list too long; and a profile that isn't an
/// agent's, or that shares its name with another agent's
/// (`ConfigFinding::SharedRules`). What was written is read again, and refused
/// unless the list is what it was with the new rule last.
pub fn add_rule(doc: &mut DocumentMut, list: &RulesOf, rule: &NewRule) -> Result<(), String> {
    let mut new = doc.clone();
    if let RulesOf::Profile(at) = list {
        materialize_implicit(&mut new);
        if profile_at(&mut new, at)?.get("type").and_then(Item::as_str) != Some("agent") {
            return Err(NOT_AN_AGENT.into());
        }
    }
    let before = rules_in(&new, list)?;
    if let Some(fault) = before.faults().first() {
        let which = match &fault.rule {
            Some((number, Some(name))) => format!("rule {number} {name:?}"),
            Some((number, None)) => format!("rule {number}"),
            None => "the list".to_owned(),
        };
        return Err(format!("The list already has an error, so no rule in it allows anything. Fix {which} first: {}", fault.why));
    }
    push_rule(&mut new, list, rule)?;

    let mut wanted = before.form().rules().to_vec();
    let number = u32::try_from(wanted.len() + 1).unwrap_or(u32::MAX);
    wanted.push(RuleForm { decision: rule.decision, name: rule.name.clone(), number, when: rule.when.clone() });
    let after = rules_in(&new, list)?;
    if let Some(fault) = after.faults().first() {
        return Err(format!("The rule can't be added: {}", fault.why));
    }
    if after.form().rules() != wanted {
        return Err("The rule can't be added to the list as the config file has it; add it there by hand.".into());
    }
    *doc = new;
    Ok(())
}

/// `list` as a load of `doc` would read it, whatever else is wrong in the file.
/// An error too when a session couldn't tell whose the list is.
fn rules_in(doc: &DocumentMut, list: &RulesOf) -> Result<RuleList, String> {
    #[derive(serde::Deserialize)]
    struct Rules {
        #[serde(default)]
        rules: RuleList,
    }
    let root = root_table(doc).map_err(|shape| shape.describe(Path::new("the config file")))?;
    let holder = match list {
        RulesOf::EveryAgent => root.get("agent"),
        RulesOf::Profile(at) => {
            let profiles = root.get("profiles").and_then(toml::Value::as_array).ok_or(PROFILES_CHANGED)?;
            let text = |profile: &toml::Value, key: &str| profile.get(key).and_then(toml::Value::as_str).map(str::to_owned);
            if let Some(name) = &at.name {
                let is_alike = |profile: &&toml::Value| {
                    text(profile, "type").as_deref() == Some("agent") && text(profile, "name").is_some_and(|other| other.eq_ignore_ascii_case(name))
                };
                let count = profiles.iter().filter(is_alike).count();
                if count > 1 {
                    return Err(format!("{count} agent profiles are named {name:?}, so nobody can say whose rules a session has. Give each its own name first."));
                }
            }
            profiles.get(at.index)
        }
    };
    let mut only = toml::Table::new();
    if let Some(rules) = holder.and_then(|holder| holder.get("rules")) {
        only.insert("rules".to_owned(), rules.clone());
    }
    // Through its text, as `read_profile`.
    let text = toml::to_string(&only).map_err(|e| e.to_string())?;
    toml::from_str::<Rules>(&text).map(|read| read.rules).map_err(|e| e.message().to_string())
}

/// What a list is in: a table with a header, or an inline one, which can only
/// have inline ones in it.
enum Holder<'a> {
    Table(&'a mut Table),
    Inline(&'a mut InlineTable),
}

fn holder<'a>(doc: &'a mut DocumentMut, list: &RulesOf) -> Option<Holder<'a>> {
    match list {
        RulesOf::EveryAgent => match doc.get_mut("agent")? {
            Item::Table(table) => Some(Holder::Table(table)),
            Item::Value(value) => value.as_inline_table_mut().map(Holder::Inline),
            Item::None | Item::ArrayOfTables(_) => None,
        },
        RulesOf::Profile(at) => match profiles_mut(doc)? {
            Profiles::Tables(profiles) => profiles.get_mut(at.index).map(Holder::Table),
            Profiles::Inline(profiles) => profiles.get_mut(at.index)?.as_inline_table_mut().map(Holder::Inline),
        },
    }
}

fn push_rule(doc: &mut DocumentMut, list: &RulesOf, rule: &NewRule) -> Result<(), String> {
    if *list == RulesOf::EveryAgent && doc.get("agent").is_none() {
        let mut agent = Table::new();
        agent.set_implicit(true);
        doc.insert("agent", Item::Table(agent));
    }
    let lost = || "The config file has no table for the rule to go in.".to_owned();
    // Below the list's last rule, else below all of what the list is in: a
    // table that is lower would be another profile's.
    let place = match holder(doc, list).ok_or_else(lost)? {
        Holder::Inline(table) => return push_inline(table.entry("rules").or_insert(Value::Array(Array::new())), rule),
        Holder::Table(table) => match table.get_mut("rules") {
            Some(Item::Value(value)) => return push_inline(value, rule),
            Some(rules @ Item::ArrayOfTables(_)) => last_position(rules),
            Some(Item::None | Item::Table(_)) | None => last_position_in(table),
        },
    };
    let mut new = table_after(doc, place);
    write_rule(&mut new, rule);
    let Some(Holder::Table(table)) = holder(doc, list) else { return Err(lost()) };
    let rules = table.entry("rules").or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    rules.as_array_of_tables_mut().ok_or_else(lost)?.push(new);
    Ok(())
}

/// Appends `rule` to the inline list `rules`, on a line of its own when the
/// others are on theirs.
fn push_inline(rules: &mut Value, rule: &NewRule) -> Result<(), String> {
    let Some(rules) = rules.as_array_mut() else { return Err("`rules` isn't a list".into()) };
    let mut table = InlineTable::new();
    write_rule(&mut table, rule);
    table.fmt();
    let mut entry = Value::InlineTable(table);
    let above = rules.iter().last().and_then(|last| last.decor().prefix()?.as_str());
    let indent = above.and_then(|text| text.rsplit_once('\n')).map(|(_, indent)| indent.to_owned());
    // A comment after the last rule's comma stays with it, as in
    // `set_global_secret`.
    let end = rules.trailing().as_str().unwrap_or_default().to_owned();
    if end.contains('#') {
        entry.decor_mut().set_prefix(format!("{end}{}", indent.unwrap_or_default()));
        rules.set_trailing("\n");
    } else if let Some(indent) = indent {
        entry.decor_mut().set_prefix(format!("\n{indent}"));
    } else if !rules.is_empty() {
        entry.decor_mut().set_prefix(" ");
    }
    rules.push_formatted(entry);
    Ok(())
}

fn write_rule(table: &mut dyn TableLike, rule: &NewRule) {
    if let Some(name) = &rule.name {
        set_value(table, "name", basic_string(name));
    }
    let decision = match rule.decision {
        RuleDecision::Allow => "allow",
        RuleDecision::Ask => "ask",
        RuleDecision::Deny => "deny",
    };
    set_value(table, "decision", Value::from(decision));
    set_value(table, "when", filter_string(&rule.when));
}

/// `text` as a filter is written by hand, in single quotes, which leave its own
/// double ones as they are; as a [`basic_string`] when it has what those can't.
fn filter_string(text: &str) -> Value {
    if text.contains(|c: char| c == '\'' || c.is_control()) {
        return basic_string(text);
    }
    format!("'{text}'").parse::<Value>().unwrap_or_else(|_| basic_string(text))
}

/// `text` as a TOML basic string (`"…"` with escapes), whatever quotes it
/// holds: what an environment value is written as, never in the single-quoted
/// or triple-quoted forms `toml_edit` would pick for it.
fn basic_string(text: &str) -> Value {
    let mut written = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\t' => written.push_str("\\t"),
            '\r' => written.push_str("\\r"),
            c if c.is_control() => written.push_str(&format!("\\u{:04X}", c as u32)),
            c => written.push(c),
        }
    }
    written.push('"');
    // Parsed, so the value keeps the representation written here.
    written.parse::<Value>().unwrap_or_else(|_| Value::from(text))
}

/// Writes the entries of `new` under `key`, those of `opened` it no longer
/// has removed and only the changed ones set, through the table-like the
/// file has (an inline table or a sub-table), so untouched entries keep
/// their comments.
fn write_entries<V: PartialEq>(
    table: &mut dyn TableLike,
    key: &str,
    opened: Option<&BTreeMap<String, V>>,
    new: &BTreeMap<String, V>,
    value: impl Fn(&V) -> Value,
) {
    if opened == Some(new) {
        return;
    }
    if new.is_empty() {
        table.remove(key);
        return;
    }
    let existing = table.get_mut(key).and_then(Item::as_table_like_mut);
    let (Some(opened), Some(entries)) = (opened, existing) else {
        let mut fresh = InlineTable::new();
        for (k, v) in new {
            fresh.insert(k, value(v));
        }
        fresh.fmt();
        set_value(table, key, Value::InlineTable(fresh));
        return;
    };
    for k in opened.keys().filter(|k| !new.contains_key(*k)) {
        entries.remove(k);
    }
    for (k, v) in new {
        if opened.get(k) != Some(v) {
            set_value(entries, k, value(v));
        }
    }
}

fn write_profile(table: &mut dyn TableLike, opened: Option<&Profile>, p: &Profile) {
    fn set_or_remove(table: &mut dyn TableLike, key: &str, value: Option<Value>) {
        match value {
            Some(v) => set_value(table, key, v),
            None => _ = table.remove(key),
        }
    }
    fn strings(items: &[String]) -> Option<Value> {
        (!items.is_empty()).then(|| Value::Array(items.iter().map(String::as_str).collect()))
    }
    // Whether a setting is to be written: it differs from the opened one.
    let changed = |same: &dyn Fn(&Profile) -> bool| opened.is_none_or(|o| !same(o));
    if changed(&|o| o.name == p.name) {
        set_value(table, "name", Value::from(p.name.as_str()));
    }
    if opened.is_none() && p.kind() == ProfileKind::Agent {
        set_value(table, "type", Value::from("agent"));
    }
    if changed(&|o| o.remote == p.remote) {
        match &p.remote {
            // The remote's name replaces whatever the file has, an old
            // inline table included; the table's keys live under `[remotes]`.
            Some(RemoteRef::Named(name)) => set_value(table, "remote", Value::from(name.as_str())),
            None => _ = table.remove("remote"),
            // Not a choice: a profile read with an inline table is saved
            // only once the editor has made one (`settings_dialog::profiles`),
            // and a table is never written.
            Some(RemoteRef::Table) => {}
        }
    }
    if changed(&|o| o.command == p.command) {
        set_or_remove(table, "command", p.command.as_deref().map(Value::from));
    }
    if changed(&|o| o.args == p.args) {
        set_or_remove(table, "args", strings(&p.args));
    }
    if changed(&|o| o.cwd == p.cwd) {
        set_or_remove(table, "cwd", p.cwd.as_deref().map(Value::from));
    }
    // Absent is the kind's default (`profiles-ask-directory` decision 6).
    if changed(&|o| o.ask_cwd == p.ask_cwd) {
        set_or_remove(table, "ask_cwd", p.ask_cwd.key().map(Value::from));
    }
    write_entries(table, "env", opened.map(|o| &o.env), &p.env, |v| basic_string(v));
    // The profile's own secrets, as its editor's Secrets field gives them
    // (`env-secrets` 6.3): the settings that differ from what it opened.
    let opened_secrets = opened.map(|o| o.secrets.map().to_strings());
    write_entries(table, "secrets", opened_secrets.as_ref(), &p.secrets.map().to_strings(), |v| Value::from(v.as_str()));
    if changed(&|o| o.theme == p.theme) {
        set_or_remove(table, "theme", p.theme.as_deref().map(Value::from));
    }
    if changed(&|o| o.font_size == p.font_size) {
        // Through the shortest decimal, so 13.3 isn't written as 13.300000190734863.
        let font_size = p.font_size.and_then(|s| s.to_string().parse::<f64>().ok()).map(Value::from);
        set_or_remove(table, "font_size", font_size);
    }
    if p.kind() == ProfileKind::Agent {
        write_entries(table, "options", opened.map(|o| &o.options), &p.options, |v| match v {
            OptionSetting::Text(text) => Value::from(text.as_str()),
            OptionSetting::Flag(on) => Value::from(*on),
        });
        // `true` is the default, so it is written only as `false`.
        if changed(&|o| o.terminals() == p.terminals()) {
            set_or_remove(table, "terminals", (!p.terminals()).then(|| Value::from(false)));
        }
        if changed(&|o| o.share_process() == p.share_process()) {
            set_or_remove(table, "share_process", (!p.share_process()).then(|| Value::from(false)));
        }
        if changed(&|o| o.brindle_tools() == p.brindle_tools()) {
            set_or_remove(table, "brindle_tools", (!p.brindle_tools()).then(|| Value::from(false)));
        }
        // `auto` is the default, so it is written as no key.
        if changed(&|o| o.billing() == p.billing()) {
            set_or_remove(table, "billing", p.billing().key().map(Value::from));
        }
    }
    // The removed tmux settings: saving a profile cleans them out of it.
    for key in ["tmux", "tmux_session", "tmux_args"] {
        set_or_remove(table, key, None);
    }
}

/// Rewrites `default_profile` when it names `old` (ignoring case, as
/// lookups do).
pub fn rename_default_profile(doc: &mut DocumentMut, old: &str, new: &str) {
    if doc.get("default_profile").and_then(|i| i.as_str()).is_some_and(|d| d.eq_ignore_ascii_case(old)) {
        set_value(doc.as_table_mut(), "default_profile", Value::from(new));
    }
}

pub fn set_default_profile(doc: &mut DocumentMut, name: &str) {
    set_value(doc.as_table_mut(), "default_profile", Value::from(name));
}

/// Removes the profile at `at` (`name` is its listed name). The last
/// profile can't go; removing the default removes `default_profile`.
pub fn delete_profile(doc: &mut DocumentMut, at: &ProfileRef, name: &str) -> Result<(), String> {
    if profile_count(doc) <= 1 {
        return Err("The last profile can't be deleted".into());
    }
    profile_at(doc, at)?;
    match profiles_mut(doc) {
        Some(Profiles::Tables(a)) => a.remove(at.index),
        Some(Profiles::Inline(a)) => _ = a.remove(at.index),
        None => {}
    }
    if doc.get("default_profile").and_then(|i| i.as_str()).is_some_and(|d| d.eq_ignore_ascii_case(name)) {
        remove_top_level(doc, "default_profile");
    }
    Ok(())
}

/// Removes a top-level key, handing the comments above it to the next
/// top-level key (or the top of the file), so they aren't lost with it.
fn remove_top_level(doc: &mut DocumentMut, key: &str) {
    let root = doc.as_table_mut();
    let prefix = root.key(key).and_then(|k| k.leaf_decor().prefix()).and_then(|p| p.as_str()).unwrap_or("").to_string();
    let keys: Vec<String> = root.iter().map(|(k, _)| k.to_string()).collect();
    let next = keys.iter().skip_while(|k| *k != key).nth(1).filter(|k| root.get(k).is_some_and(|i| i.is_value())).cloned();
    root.remove(key);
    if prefix.is_empty() {
        return;
    }
    let decor = match next.and_then(|next| root.key_mut(&next)) {
        Some(mut k) => {
            let old = k.leaf_decor().prefix().and_then(|p| p.as_str()).unwrap_or("").to_string();
            k.leaf_decor_mut().set_prefix(format!("{prefix}{old}"));
            return;
        }
        None => root.decor_mut(),
    };
    let old = decor.prefix().and_then(|p| p.as_str()).unwrap_or("").to_string();
    decor.set_prefix(format!("{prefix}{old}"));
}

/// Swaps the profile at `at` with its neighbour above (`up`) or below.
/// Returns its new index. Each profile keeps its comments; the places in
/// the file keep theirs.
pub fn move_profile(doc: &mut DocumentMut, at: &ProfileRef, up: bool) -> Result<usize, String> {
    profile_at(doc, at)?;
    let count = profile_count(doc);
    let (i, j) = match up {
        true if at.index > 0 => (at.index - 1, at.index),
        false if at.index + 1 < count => (at.index, at.index + 1),
        _ => return Ok(at.index),
    };
    match profiles_mut(doc) {
        Some(Profiles::Tables(a)) => {
            let (first, second) = (a.get(i).cloned().unwrap(), a.get(j).cloned().unwrap());
            // Tables are written in document position order, so the
            // positions stay where they are and the contents swap.
            let (pi, pj) = (first.position(), second.position());
            let place = |mut t: Table, pos: Option<usize>| {
                if let Some(pos) = pos {
                    place_table(&mut t, pos);
                }
                t
            };
            *a.get_mut(i).unwrap() = place(second, pi);
            *a.get_mut(j).unwrap() = place(first, pj);
        }
        Some(Profiles::Inline(a)) => {
            let first = a.get(i).cloned().unwrap();
            let second = a.get(j).cloned().unwrap();
            let (di, dj) = (first.decor().clone(), second.decor().clone());
            let place = |mut v: Value, decor: toml_edit::Decor| {
                *v.decor_mut() = decor;
                v
            };
            *a.get_mut(i).unwrap() = place(second, di);
            *a.get_mut(j).unwrap() = place(first, dj);
        }
        None => {}
    }
    Ok(if up { i } else { j })
}

/// Moves `table` to `position` with every table inside it: one left where it
/// was would be written below another profile's header, and so be that
/// profile's (its permission rules, its options). Those of one position are
/// written in the order they are held, a table before those inside it.
fn place_table(table: &mut Table, position: usize) {
    table.set_position(position);
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(inner) => place_table(inner, position),
            Item::ArrayOfTables(array) => array.iter_mut().for_each(|inner| place_table(inner, position)),
            Item::None | Item::Value(_) => {}
        }
    }
}

/// Calls `f` with each table that may hold a `theme` key (the root, then
/// each profile) and a description of it for messages.
fn for_each_reference_slot(doc: &mut DocumentMut, mut f: impl FnMut(&mut dyn TableLike, String)) {
    f(doc.as_table_mut(), "the global theme".to_string());
    for_each_profile(doc, f);
}

/// Calls `f` with each profile's table and a description of it for messages.
fn for_each_profile(doc: &mut DocumentMut, mut f: impl FnMut(&mut dyn TableLike, String)) {
    match doc.get_mut("profiles") {
        Some(Item::ArrayOfTables(array)) => {
            for table in array.iter_mut() {
                let what = profile_name(table);
                f(table, what);
            }
        }
        Some(Item::Value(Value::Array(array))) => {
            for value in array.iter_mut() {
                if let Value::InlineTable(table) = value {
                    let what = profile_name(table);
                    f(table, what);
                }
            }
        }
        _ => {}
    }
}

fn profile_name(table: &dyn TableLike) -> String {
    match table.get("name").and_then(|i| i.as_str()) {
        Some(name) => format!("profile {name:?}"),
        None => "a profile".to_string(),
    }
}

// ---- remotes ------------------------------------------------------------------

fn remotes_table_mut(doc: &mut DocumentMut) -> &mut dyn TableLike {
    if !doc.get("remotes").is_some_and(|i| i.is_table_like()) {
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert("remotes", Item::Table(table));
    }
    doc["remotes"].as_table_like_mut().expect("remotes table")
}

/// Writes `[remotes.<name>]` with the keys of `remote`: blank optional keys
/// are absent, `connect_at_launch` only when on, and the keys of the other
/// kind are removed. An existing table keeps its place and comments.
pub fn upsert_remote(doc: &mut DocumentMut, name: &str, remote: &Remote) {
    fn set_or_remove(table: &mut dyn TableLike, key: &str, value: Option<Value>) {
        match value {
            Some(v) => set_value(table, key, v),
            None => _ = table.remove(key),
        }
    }
    if !remotes_table_mut(doc).get(name).is_some_and(|i| i.is_table_like()) {
        let new = new_table(doc, "remotes");
        remotes_table_mut(doc).insert(name, Item::Table(new));
    }
    let remotes = remotes_table_mut(doc);
    let table = remotes.get_mut(name).and_then(|i| i.as_table_like_mut()).expect("remote table");
    match &remote.target {
        RemoteTarget::Ssh { host, user, port, identity_file, ssh_args } => {
            set_value(table, "type", Value::from("ssh"));
            set_value(table, "host", Value::from(host.as_str()));
            set_or_remove(table, "user", user.as_deref().map(Value::from));
            set_or_remove(table, "port", port.map(|port| Value::from(i64::from(port))));
            set_or_remove(table, "identity_file", identity_file.as_deref().map(Value::from));
            let args = (!ssh_args.is_empty()).then(|| Value::Array(ssh_args.iter().map(String::as_str).collect()));
            set_or_remove(table, "ssh_args", args);
            for key in ["engine", "container"] {
                table.remove(key);
            }
        }
        RemoteTarget::Container { engine, container, user } => {
            set_value(table, "type", Value::from("container"));
            set_value(table, "engine", Value::from(engine.as_str()));
            set_value(table, "container", Value::from(container.as_str()));
            set_or_remove(table, "user", user.as_deref().map(Value::from));
            for key in ["host", "port", "identity_file", "ssh_args"] {
                table.remove(key);
            }
        }
    }
    // Written only when on: off is the default.
    set_or_remove(table, "connect_at_launch", remote.connect_at_launch.then(|| Value::from(true)));
    set_or_remove(table, "attachments_dir", remote.attachments_dir.as_deref().map(Value::from));
    // Written only when set: absent is the home directory.
    set_or_remove(table, "cwd", remote.cwd.as_deref().filter(|dir| !dir.is_empty()).map(Value::from));
    // The remote's secrets, as its editor's Secrets field gives them: only
    // the entries that differ from the table's own are written.
    let current: BTreeMap<String, String> = table
        .get("secrets")
        .and_then(Item::as_table_like)
        .into_iter()
        .flat_map(|entries| entries.iter())
        .filter_map(|(var, item)| Some((var.to_string(), item.as_str()?.to_string())))
        .collect();
    write_entries(table, "secrets", Some(&current), &remote.secrets.map().to_strings(), |v| Value::from(v.as_str()));
}

/// Renames `[remotes.<old>]` and every profile's `remote = "<old>"`.
pub fn rename_remote(doc: &mut DocumentMut, old: &str, new: &str) -> Result<(), String> {
    let remotes = remotes_table_mut(doc);
    if remotes.contains_key(new) {
        return Err(format!("a remote named {new:?} already exists"));
    }
    let Some(item) = remotes.remove(old) else {
        return Err(format!("no remote named {old:?}"));
    };
    remotes.insert(new, item);
    for_each_profile(doc, |table, _| {
        if table.get("remote").and_then(|i| i.as_str()) == Some(old) {
            set_value(table, "remote", Value::from(new));
        }
    });
    Ok(())
}

/// Removes `[remotes.<name>]`, refusing while a profile names it.
pub fn delete_remote(doc: &mut DocumentMut, name: &str) -> Result<(), String> {
    let users = remote_users(doc, name);
    if !users.is_empty() {
        return Err(format!("{name:?} is used by {}", users.join(", ")));
    }
    match remotes_table_mut(doc).remove(name) {
        Some(_) => Ok(()),
        None => Err(format!("no remote named {name:?}")),
    }
}

/// The profiles that set `remote = "<name>"`, by their `name`, in the
/// file's order (`profile "A8 shell"`; `a profile` for one with no name).
pub fn remote_users(doc: &DocumentMut, name: &str) -> Vec<String> {
    profile_remotes(doc).into_iter().filter(|(_, remote)| remote.as_deref() == Some(name)).map(|(profile, _)| profile).collect()
}

/// Each profile's description (`profile "A8 shell"`) and its `remote` when
/// that is a string, in the file's order.
pub fn profile_remotes(doc: &DocumentMut) -> Vec<(String, Option<String>)> {
    fn of(table: &dyn TableLike) -> (String, Option<String>) {
        (profile_name(table), table.get("remote").and_then(|i| i.as_str()).map(str::to_owned))
    }
    match doc.get("profiles") {
        Some(Item::ArrayOfTables(array)) => array.iter().map(|table| of(table)).collect(),
        Some(Item::Value(Value::Array(array))) => {
            array.iter().filter_map(Value::as_inline_table).map(|table| of(table)).collect()
        }
        Some(_) | None => Vec::new(),
    }
}

/// Each remote by name, with the error of one that can't be read.
pub type NamedRemotes = Vec<(String, Result<Remote, String>)>;

/// The `[remotes.*]` tables, each read on its own so one bad remote (or an
/// error elsewhere in the file) doesn't hide the others. Sorted by name.
///
/// A missing `remotes` key is no remotes; one that isn't a table is a
/// [`Shape`] error, as is a document the plain parser refuses.
pub fn named_remotes(doc: &DocumentMut) -> Result<NamedRemotes, Shape> {
    let root = root_table(doc)?;
    let remotes = match root.get("remotes") {
        None => return Ok(Vec::new()),
        Some(toml::Value::Table(remotes)) => remotes,
        Some(_) => return Err(Shape::NotATable("remotes")),
    };
    Ok(remotes
        .iter()
        .map(|(name, value)| (name.clone(), value.clone().try_into::<Remote>().map_err(|e| e.message().to_string())))
        .collect())
}

/// The top-level `global_secrets` (OpenSpec change
/// `secrets-editors-and-global-switch`), read on its own so an error
/// elsewhere in the file doesn't hide it: none when the key is missing, or
/// the reason it isn't a list of global secrets.
pub fn global_secrets(doc: &DocumentMut) -> Result<crate::config::GlobalSecrets, String> {
    let root = root_table(doc).map_err(|shape| match shape {
        Shape::Unparsable(why) => why,
        Shape::NotAnArray(key) | Shape::NotATable(key) => format!("`{key}` has the wrong shape"),
    })?;
    let Some(list) = root.get("global_secrets") else { return Ok(Default::default()) };
    let list: crate::config::GlobalSecrets = list.clone().try_into().map_err(|e: toml::de::Error| e.message().to_string())?;
    match list.problem() {
        Some((entry, problem)) => Err(format!("global_secrets: `{entry}`: {problem}")),
        None => Ok(list),
    }
}

// ---- fonts --------------------------------------------------------------------

/// The terminal font's table.
pub const FONT_TABLE: &str = "font";
/// The chrome font's table.
pub const UI_FONT_TABLE: &str = "ui_font";

/// `[<table>]` (`font` or `ui_font`), created when missing. A new
/// `[ui_font]` is placed right after `[font]`.
fn font_table_mut<'a>(doc: &'a mut DocumentMut, table: &str) -> &'a mut dyn TableLike {
    if !doc.get(table).is_some_and(|i| i.is_table_like()) {
        let mut new = Table::new();
        if table == UI_FONT_TABLE
            && let Some(position) = doc.get(FONT_TABLE).and_then(|i| i.as_table()).and_then(|t| t.position())
        {
            // Tables print in position order, and one of equal position
            // after the tables before it in the document.
            new.set_position(position);
        }
        doc.insert(table, Item::Table(new));
    }
    doc[table].as_table_like_mut().expect("font table")
}

/// Puts `family` first in `[<table>].family`, keeping the list's other
/// entries after it (minus case-insensitive copies of `family`) as
/// fallbacks, or, with `None` ("Default"), removes `family` so Brindle's
/// built-in list applies. A table left empty goes too, unless it carries
/// comments.
pub fn set_font_family(doc: &mut DocumentMut, table: &str, family: Option<&str>) {
    let Some(family) = family else {
        let Some(t) = doc.get_mut(table).and_then(|i| i.as_table_like_mut()) else { return };
        let Some(left) = remove_keeping_comments(t, "family") else { return };
        let empty = t.is_empty();
        let Some(t) = doc.get_mut(table).and_then(|i| i.as_table_mut()) else {
            // Dotted keys or an inline table: no header to keep comments on.
            if empty {
                doc.remove(table);
            }
            return;
        };
        if !empty && left.is_empty() {
            return;
        }
        // Comments with no key after them to go to are kept above the
        // header; an empty table without comments goes.
        let header = t.decor().prefix().and_then(|p| p.as_str()).unwrap_or("").to_string();
        if !empty || header.contains('#') || !left.is_empty() {
            t.decor_mut().set_prefix(format!("{header}{left}"));
        } else {
            doc.remove(table);
        }
        return;
    };
    let t = font_table_mut(doc, table);
    let mut list = Array::new();
    list.push(family);
    for other in t.get("family").and_then(|i| i.as_array()).into_iter().flat_map(|a| a.iter()) {
        if let Some(other) = other.as_str().filter(|o| !o.eq_ignore_ascii_case(family)) {
            list.push(other);
        }
    }
    set_value(t, "family", Value::Array(list));
}

/// Sets `[font].<key>` (`size` or `line_height`), whole numbers without a
/// fraction.
pub fn set_font_number(doc: &mut DocumentMut, key: &str, value: f32) {
    let value = if value.fract() == 0.0 && value.abs() < 1e9 {
        Value::from(value as i64)
    } else {
        // The f32's shortest form, not its f64 widening (1.3, not 1.2999…).
        Value::from(value.to_string().parse::<f64>().unwrap_or(value as f64))
    };
    set_value(font_table_mut(doc, FONT_TABLE), key, value);
}

// ---- clipboard ----------------------------------------------------------------

/// The top-level key that says whether a finished selection is copied to the
/// clipboard.
pub const COPY_ON_SELECT: &str = "copy_on_select";
/// The top-level key that says what a right press does.
pub const RIGHT_CLICK: &str = "right_click";

/// The Clipboard section's two settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardValues {
    pub copy_on_select: bool,
    pub right_click: RightClick,
}

impl ClipboardValues {
    /// The values `config` holds.
    pub fn of(config: &Config) -> Self {
        Self { copy_on_select: config.copy_on_select, right_click: config.right_click }
    }
}

impl Default for ClipboardValues {
    /// What a config without either key gives.
    fn default() -> Self {
        Self::of(&Config::default())
    }
}

/// `copy_on_select` and `right_click` from the file, read on their own so
/// that a mistake elsewhere in it doesn't hide them. A missing key takes its
/// default, and so does one set to a value of the wrong kind, which gets a
/// note naming the key (one per key, in that order).
pub fn clipboard_values(doc: &DocumentMut) -> (ClipboardValues, Vec<String>) {
    let defaults = ClipboardValues::default();
    let mut notes = Vec::new();
    let mut wrong = |key: &str, want: &str, shown: &str| {
        notes.push(format!("{key} isn't {want}, so its switch shows {shown}"));
    };
    let on_off = |on: bool| if on { "on" } else { "off" };
    let copy_on_select = match doc.get(COPY_ON_SELECT).map(|item| item.as_bool()) {
        None => defaults.copy_on_select,
        Some(Some(on)) => on,
        Some(None) => {
            wrong(COPY_ON_SELECT, "true or false", on_off(defaults.copy_on_select));
            defaults.copy_on_select
        }
    };
    let right_click = match doc.get(RIGHT_CLICK).map(|item| item.as_str().and_then(RightClick::from_word)) {
        None => defaults.right_click,
        Some(Some(value)) => value,
        Some(None) => {
            let want = format!("{:?} or {:?}", RightClick::Nothing.word(), RightClick::Paste.word());
            wrong(RIGHT_CLICK, &want, on_off(defaults.right_click == RightClick::Paste));
            defaults.right_click
        }
    };
    (ClipboardValues { copy_on_select, right_click }, notes)
}

/// Writes one Clipboard setting's top-level key, in its place when the file
/// has it (keeping its trailing comment), else after the other top-level
/// keys.
pub fn set_clipboard(doc: &mut DocumentMut, change: ClipboardChange) {
    let (key, value) = match change {
        ClipboardChange::CopyOnSelect(on) => (COPY_ON_SELECT, Value::from(on)),
        ClipboardChange::RightClick(value) => (RIGHT_CLICK, Value::from(value.word())),
    };
    set_value(doc.as_table_mut(), key, value);
}

/// Removes `key` from `table`, handing the comments above it to the next
/// key in the table. Returns the comments no key took (empty when there
/// were none, or a key took them), or `None` if `key` wasn't there.
fn remove_keeping_comments(table: &mut dyn TableLike, key: &str) -> Option<String> {
    let prefix = table.key(key)?.leaf_decor().prefix().and_then(|p| p.as_str()).unwrap_or("").to_string();
    let keys: Vec<String> = table.iter().map(|(k, _)| k.to_string()).collect();
    let next = keys.iter().skip_while(|k| *k != key).nth(1).cloned();
    table.remove(key);
    let comments: String = prefix.lines().filter(|l| l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect();
    if comments.is_empty() {
        return Some(comments);
    }
    match next.and_then(|next| table.key_mut(&next)) {
        Some(mut next) => {
            let old = next.leaf_decor().prefix().and_then(|p| p.as_str()).unwrap_or("").to_string();
            next.leaf_decor_mut().set_prefix(format!("{comments}{old}"));
            Some(String::new())
        }
        None => Some(comments),
    }
}

/// Sets `key` to `value`, keeping the old value's surrounding whitespace and
/// trailing comment.
fn set_value(table: &mut dyn TableLike, key: &str, mut value: Value) {
    if let Some(old) = table.get(key).and_then(|i| i.as_value()) {
        *value.decor_mut() = old.decor().clone();
    } else {
        value.decor_mut().clear();
    }
    match table.get_mut(key) {
        Some(item) => *item = Item::Value(value),
        None => _ = table.insert(key, Item::Value(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Color, builtin_theme};

    const SAMPLE: &str = r##"# My config
default_profile = "Shell"

# Pick a theme.
theme = "mine" # the one I like

[[profiles]]
name = "Shell"

[[profiles]]
name = "Work"
theme = "mine"

# A dark one.
[themes.mine]
background = "#000000" # pure black

[themes.broken]
background = "nope"

# ---- keys ----
[keybindings]
"ctrl-shift-x" = "none"
"##;

    fn doc() -> DocumentMut {
        parse(SAMPLE).unwrap()
    }

    fn reparse(doc: &DocumentMut) -> crate::config::Config {
        crate::config::Config::parse(&doc.to_string()).unwrap_or_else(|e| panic!("{e:#}\n{doc}")).config
    }

    #[test]
    fn global_theme_keeps_comments() {
        let mut doc = doc();
        set_global_theme(&mut doc, "tokyo-night");
        let text = doc.to_string();
        assert_eq!(text, SAMPLE.replace(r#"theme = "mine" # the one"#, r#"theme = "tokyo-night" # the one"#));
    }

    fn strings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(var, name)| (var.to_string(), name.to_string())).collect()
    }

    /// [`SAMPLE`] without its broken theme, so the result parses.
    fn valid_doc() -> DocumentMut {
        parse(&SAMPLE.replace("[themes.broken]\nbackground = \"nope\"\n", "")).unwrap()
    }

    fn secret_map(pairs: &BTreeMap<String, String>) -> crate::config::SecretsTable {
        crate::secrets::names::SecretMap::of(pairs.iter().map(|(v, n)| {
            (crate::secrets::names::EnvVar::parse(v).unwrap(), crate::secrets::names::SecretName::parse(n).unwrap())
        }))
        .into()
    }

    /// `secrets-editors-and-global-switch` 1.6: a name is listed in
    /// `global_secrets` and taken out again, the other entries and the
    /// file's comments kept, and the key goes when its list is left empty.
    #[test]
    fn global_secrets_are_listed_and_unlisted_with_comments_kept() {
        let mut doc = valid_doc();
        set_global_secret(&mut doc, "GITHUB_TOKEN", true);
        assert!(doc.to_string().contains("global_secrets = [\"GITHUB_TOKEN\"]\n"), "{doc}");
        assert_eq!(reparse(&doc).global_secrets.list().len(), 1);
        set_global_secret(&mut doc, "GITHUB_TOKEN", true);
        assert_eq!(reparse(&doc).global_secrets.list().len(), 1, "listed once");
        let mut doc = parse(&doc.to_string().replace("[\"GITHUB_TOKEN\"]", "[\n  \"GITHUB_TOKEN\", # mine\n]")).unwrap();
        set_global_secret(&mut doc, "OPENAI_API_KEY", true);
        let text = doc.to_string();
        assert!(text.contains("\"GITHUB_TOKEN\", # mine"), "{text}");
        let listed = reparse(&doc);
        let names: Vec<&str> = listed.global_secrets.list().iter().map(|g| g.name().as_str()).collect();
        assert_eq!(names, ["GITHUB_TOKEN", "OPENAI_API_KEY"]);
        set_global_secret(&mut doc, "GITHUB_TOKEN", false);
        set_global_secret(&mut doc, "NOT_THERE", false);
        assert_eq!(reparse(&doc).global_secrets.list().len(), 1);
        set_global_secret(&mut doc, "OPENAI_API_KEY", false);
        assert!(!doc.to_string().contains("global_secrets"), "{doc}");
        assert!(reparse(&doc).global_secrets.is_empty());
        assert!(global_secrets(&doc).unwrap().is_empty());
        let bad = parse("global_secrets = [\"openai-work\"]\n").unwrap();
        assert!(global_secrets(&bad).unwrap_err().contains("openai-work"));
    }

    /// A `global_secrets` list left empty stays for a comment above its key
    /// (the only comment), and goes when nothing is commented.
    #[test]
    fn an_emptied_global_secrets_list_keeps_a_comment_above_its_key() {
        let mut doc = parse("# which secrets every start gets\nglobal_secrets = [\"GITHUB_TOKEN\"]\n").unwrap();
        set_global_secret(&mut doc, "GITHUB_TOKEN", false);
        let text = doc.to_string();
        assert!(text.contains("# which secrets every start gets\nglobal_secrets = []"), "{text}");
        let mut plain = parse("global_secrets = [\"GITHUB_TOKEN\"]\n").unwrap();
        set_global_secret(&mut plain, "GITHUB_TOKEN", false);
        assert!(!plain.to_string().contains("global_secrets"), "{plain}");
    }

    /// `secrets-editors-and-global-switch` 1.6: a remote's `secrets` is
    /// written inline, and a save of the remote through its editor leaves
    /// it as it is.
    #[test]
    fn a_remotes_secrets_are_written_and_kept_by_a_remote_save() {
        let mut doc = parse("[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\n").unwrap();
        let map = strings(&[("OPENAI_API_KEY", "openai-work")]);
        let a8 = crate::config::RemoteName::new("a8").unwrap();
        let target = reparse(&doc).remote(&a8).unwrap().target.clone();
        let mut edited = Remote::new(target);
        edited.secrets = secret_map(&map);
        upsert_remote(&mut doc, "a8", &edited);
        assert_eq!(reparse(&doc).remote(&a8).unwrap().secrets.map().to_strings(), map);
        edited.cwd = Some("/srv".into());
        upsert_remote(&mut doc, "a8", &edited);
        assert_eq!(reparse(&doc).remote(&a8).unwrap().secrets.map().to_strings(), map, "kept by a save that keeps them");
        // The editor's Secrets list: emptied, they go.
        edited.secrets = Default::default();
        upsert_remote(&mut doc, "a8", &edited);
        assert!(reparse(&doc).remote(&a8).unwrap().secrets.is_empty());
        assert!(!doc.to_string().contains("secrets"), "{doc}");
    }

    /// `secrets-editors-and-global-switch` 1.6: a profile's `env` and
    /// `secrets` are written inline, edited entry by entry (a value with
    /// quotes as a TOML string, no shell quoting), and kept by a save that
    /// leaves them.
    #[test]
    fn a_profiles_env_and_secrets_are_written_and_kept_by_a_profile_save() {
        let mut doc = valid_doc();
        let at = ProfileRef { index: 1, name: Some("Work".into()) };
        let map = strings(&[("OPENAI_API_KEY", "openai")]);
        let opened = reparse(&doc).profiles.into_iter().find(|p| p.name == "Work").unwrap();
        let mut with_secrets = opened.clone();
        with_secrets.secrets = secret_map(&map);
        with_secrets.env.insert("GREETING".into(), "it's \"here\"".into());
        upsert_profile(&mut doc, Some(&at), Some(&opened), &with_secrets).unwrap();
        assert!(doc.to_string().contains("secrets = { OPENAI_API_KEY = \"openai\" }"), "{doc}");
        assert!(doc.to_string().contains(r#"GREETING = "it's \"here\"""#), "{doc}");
        let work = reparse(&doc).profiles.into_iter().find(|p| p.name == "Work").unwrap();
        assert_eq!(work.secrets.map().to_strings(), map);
        assert_eq!(work.env.get("GREETING").map(String::as_str), Some("it's \"here\""));
        let mut renamed = work.clone();
        renamed.theme = None;
        upsert_profile(&mut doc, Some(&at), Some(&work), &renamed).unwrap();
        let work = reparse(&doc).profiles.into_iter().find(|p| p.name == "Work").unwrap();
        assert_eq!(work.secrets.map().to_strings(), map, "a save that didn't change them keeps them");
        // The editor's Secrets field: a changed map is written, an emptied one removed.
        let mut changed = work.clone();
        let two = strings(&[("OPENAI_API_KEY", "openai"), ("GITHUB_TOKEN", "github")]);
        changed.secrets = crate::secrets::names::SecretMap::of(
            two.iter().map(|(v, n)| {
                (crate::secrets::names::EnvVar::parse(v).unwrap(), crate::secrets::names::SecretName::parse(n).unwrap())
            }),
        )
        .into();
        upsert_profile(&mut doc, Some(&at), Some(&work), &changed).unwrap();
        let after = reparse(&doc).profiles.into_iter().find(|p| p.name == "Work").unwrap();
        assert_eq!(after.secrets.map().to_strings(), two);
        let mut emptied = after.clone();
        emptied.secrets = Default::default();
        upsert_profile(&mut doc, Some(&at), Some(&after), &emptied).unwrap();
        let after = reparse(&doc).profiles.into_iter().find(|p| p.name == "Work").unwrap();
        assert!(after.secrets.is_empty() && !doc.to_string().contains("secrets"), "{doc}");
    }

    /// An environment value is written as a basic string, escapes and all.
    #[test]
    fn a_value_with_quotes_is_a_basic_string() {
        let value = "it's \"here\"\\ \n\u{7}";
        let written = basic_string(value);
        assert_eq!(written.to_string(), r#""it's \"here\"\\ \n\u0007""#);
        let doc = parse(&format!("a = {written}")).unwrap();
        assert_eq!(doc["a"].as_str(), Some(value));
    }

    #[test]
    fn global_theme_added_when_missing() {
        let mut doc = parse("# hi\n[keybindings]\n").unwrap();
        set_global_theme(&mut doc, "gruvbox-dark");
        // The comment belongs to the table header, so the key goes above it.
        assert_eq!(doc.to_string(), "theme = \"gruvbox-dark\"\n# hi\n[keybindings]\n");
    }

    #[test]
    fn upsert_existing_theme_keeps_place_and_comments() {
        let mut doc = doc();
        let theme = builtin_theme("tokyo-night").unwrap();
        upsert_theme(&mut doc, "mine", &theme);
        let text = doc.to_string();
        assert!(text.contains("# A dark one.\n[themes.mine]\nbackground = \"#1a1b26\" # pure black\n"), "{text}");
        // Still before [themes.broken] and the keybindings, which are untouched.
        let mine = text.find("[themes.mine]").unwrap();
        assert!(mine < text.find("[themes.broken]").unwrap());
        assert!(text.ends_with("# ---- keys ----\n[keybindings]\n\"ctrl-shift-x\" = \"none\"\n"), "{text}");
        assert!(text.contains("ansi = [\"#15161e\", \"#f7768e\""), "{text}");
        assert!(text.contains("\"#a9b1d6\",\n         \"#414868\""), "{text}");
        let mut doc = doc.clone();
        themes_table_mut(&mut doc).remove("broken");
        let config = reparse(&doc);
        assert_eq!(config.themes["mine"], theme.with_effective_colors());
    }

    #[test]
    fn upsert_new_theme_goes_after_the_last_theme() {
        let mut doc = doc();
        let theme = builtin_theme("gruvbox-dark").unwrap();
        upsert_theme(&mut doc, "new one", &theme);
        let text = doc.to_string();
        let new = text.find("[themes.\"new one\"]").unwrap_or_else(|| panic!("{text}"));
        assert!(new > text.find("[themes.broken]").unwrap());
        assert!(new < text.find("[keybindings]").unwrap());
    }

    #[test]
    fn upsert_into_a_file_without_themes() {
        let mut doc = parse("theme = \"x\"\n\n[keybindings]\n").unwrap();
        let theme = builtin_theme("brindle-light").unwrap();
        upsert_theme(&mut doc, "light", &theme);
        let config = reparse(&doc);
        assert_eq!(config.themes["light"], theme.with_effective_colors());
        assert!(!doc.to_string().contains("[themes]\n"), "{doc}");
    }

    #[test]
    fn cleared_selection_foreground_is_omitted() {
        let mut doc = doc();
        let mut theme = builtin_theme("solarized-dark").unwrap();
        upsert_theme(&mut doc, "sol", &theme);
        assert!(doc.to_string().contains("selection_foreground"));
        theme.selection_foreground = None;
        upsert_theme(&mut doc, "sol", &theme);
        assert!(!doc.to_string().contains("selection_foreground"));
    }

    #[test]
    fn rename_updates_references() {
        let mut doc = doc();
        rename_theme(&mut doc, "mine", "ours").unwrap();
        let text = doc.to_string();
        assert!(!text.contains("mine"), "{text}");
        assert!(text.contains("theme = \"ours\" # the one I like"));
        assert!(text.contains("name = \"Work\"\ntheme = \"ours\""));
        assert!(text.contains("# A dark one.\n[themes.ours]\nbackground = \"#000000\" # pure black"), "{text}");
        assert!(rename_theme(&mut doc, "ours", "broken").is_err());
        assert!(rename_theme(&mut doc, "nothing", "x").is_err());
    }

    #[test]
    fn references_and_delete() {
        let mut doc = doc();
        assert_eq!(theme_references(&mut doc, "mine"), ["the global theme", "profile \"Work\""]);
        assert!(theme_references(&mut doc, "broken").is_empty());
        let err = delete_theme(&mut doc, "mine").unwrap_err();
        assert!(err.contains("profile \"Work\""), "{err}");
        assert!(doc.to_string().contains("[themes.mine]"));
        delete_theme(&mut doc, "broken").unwrap();
        assert!(!doc.to_string().contains("broken"));
        assert!(delete_theme(&mut doc, "broken").is_err());
    }

    #[test]
    fn custom_themes_are_read_one_by_one() {
        // An unknown top-level key makes the whole Config invalid, but the
        // themes are still listed.
        let doc = parse(&format!("fontsize = 3\n{SAMPLE}")).unwrap();
        let themes = custom_themes(&doc).unwrap();
        let names: Vec<&str> = themes.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["broken", "mine"]);
        assert!(themes[0].1.as_ref().unwrap_err().contains("invalid color"));
        assert_eq!(themes[1].1.as_ref().unwrap().background, Color::hex(0));
    }

    #[test]
    fn themes_that_are_not_a_table_are_a_shape_error() {
        let doc = parse("themes = 3\n").unwrap();
        assert_eq!(custom_themes(&doc).unwrap_err(), Shape::NotATable("themes"));
        let doc = parse("themes = [\"a\"]\n").unwrap();
        assert_eq!(custom_themes(&doc).unwrap_err(), Shape::NotATable("themes"));
        assert_eq!(
            Shape::NotATable("themes").describe(Path::new("/c/config.toml")),
            "themes in /c/config.toml is not a table"
        );
    }

    #[test]
    fn profiles_that_are_not_an_array_are_a_shape_error() {
        let doc = parse("profiles = \"x\"\n").unwrap();
        assert_eq!(profiles(&doc).unwrap_err(), Shape::NotAnArray("profiles"));
        let doc = parse("[profiles]\nname = \"x\"\n").unwrap();
        assert_eq!(profiles(&doc).unwrap_err(), Shape::NotAnArray("profiles"));
        assert_eq!(
            Shape::NotAnArray("profiles").describe(Path::new("/c/config.toml")),
            "profiles in /c/config.toml is not an array"
        );
    }

    #[test]
    fn a_missing_key_is_empty() {
        let doc = parse("theme = \"x\"\n").unwrap();
        assert!(custom_themes(&doc).unwrap().is_empty());
        assert!(profiles(&doc).unwrap().is_empty());
        // A file that doesn't exist reads as an empty document.
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        let doc = document_in(Path::new("/c/config.toml"), &text_from(Path::new("/c/config.toml"), Err(missing))).unwrap();
        assert!(profiles(&doc).unwrap().is_empty());
    }

    #[test]
    fn a_document_that_cant_be_read_names_the_path_and_cause() {
        let path = Path::new("/c/config.toml");
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let err = document_in(path, &text_from(path, Err(denied))).unwrap_err();
        assert!(err.starts_with("reading /c/config.toml: ") && err.contains("ermission denied"), "{err}");
        let err = document_in(path, &text_from(path, Ok("[broken\n".into()))).unwrap_err();
        assert!(err.starts_with("/c/config.toml isn't valid TOML: "), "{err}");
    }

    #[test]
    fn names() {
        assert_eq!(validate_theme_name("  mine ", ["other"]).unwrap(), "mine");
        assert!(validate_theme_name("   ", []).is_err());
        assert!(validate_theme_name("tokyo-night", []).unwrap_err().contains("built-in"));
        assert!(validate_theme_name("other", ["other"]).unwrap_err().contains("already exists"));
        assert_eq!(unused_name("tokyo-night", ["x"]), "tokyo-night-custom");
        assert_eq!(unused_name("tokyo-night", ["tokyo-night-custom"]), "tokyo-night-custom-2");
        assert_eq!(unused_name("mine-custom-2", ["mine-custom", "mine-custom-2"]), "mine-custom-3");
    }

    #[test]
    fn copies_keep_effective_colors() {
        let tokyo = builtin_theme("tokyo-night").unwrap();
        let copy = Theme { accent: None, cursor_text: None, ..tokyo.clone() }.with_effective_colors();
        assert_eq!(copy.accent, Some(tokyo.ansi[4]));
        assert_ne!(copy.accent, builtin_theme("brindle-dark").unwrap().accent);
        assert_eq!(copy.cursor_text, Some(tokyo.background));
    }

    /// A fresh directory for one test, removed when it ends.
    fn temp_dir(name: &str) -> crate::test_support::TempDir {
        crate::test_support::TempDir::new(&format!("config-edit-{name}"))
    }

    #[test]
    fn save_refuses_malformed_files() {
        let dir = temp_dir("malformed-save");
        let path = dir.join("config.toml");
        let text = "theme = \"x\"\n[broken\n";
        std::fs::write(&path, text).unwrap();
        let err = save(&path, |doc| {
            set_global_theme(doc, "y");
            Ok(())
        })
        .unwrap_err();
        assert!(err.contains("not valid TOML"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert!(!dir.join("config.toml.tmp").exists());
    }

    #[test]
    fn save_starts_from_the_default_config() {
        let dir = temp_dir("missing");
        let path = dir.join("sub/config.toml");
        save(&path, |doc| {
            set_global_theme(doc, "gruvbox-dark");
            Ok(())
        })
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, DEFAULT_CONFIG.replace("theme = \"brindle-dark\"", "theme = \"gruvbox-dark\""));
    }

    #[test]
    fn edits_refused_on_malformed_file() {
        let dir = temp_dir("malformed-edit");
        let path = dir.join("config.toml");
        let text = "theme = \"x\n";
        std::fs::write(&path, text).unwrap();
        let err = save(&path, |doc| {
            set_global_theme(doc, "y");
            Ok(())
        })
        .unwrap_err();
        assert!(err.contains("not valid TOML"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    // Windows needs Developer Mode or elevation to create symlinks.
    #[cfg(unix)]
    #[test]
    fn save_writes_through_symlinks() {
        let dir = temp_dir("symlink");
        let target = dir.join("real.toml");
        let link = dir.join("config.toml");
        std::fs::write(&target, "theme = \"a\"\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        save(&link, |doc| {
            set_global_theme(doc, "b");
            Ok(())
        })
        .unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "theme = \"b\"\n");
    }

    #[test]
    fn failed_edit_writes_nothing() {
        let dir = temp_dir("failed-edit");
        let path = dir.join("config.toml");
        std::fs::write(&path, SAMPLE).unwrap();
        assert!(save(&path, |doc| delete_theme(doc, "mine")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SAMPLE);
    }

    // ---- profiles ----

    fn shell_ref() -> ProfileRef {
        ProfileRef { index: 0, name: Some("Shell".into()) }
    }

    fn names_of(doc: &DocumentMut) -> Vec<String> {
        profiles(doc).unwrap().into_iter().map(|(_, p)| p.map(|p| p.name).unwrap_or_else(|e| format!("error: {e}"))).collect()
    }

    #[test]
    fn profiles_are_read_one_by_one() {
        let doc = parse("fontsize = 3\n[[profiles]]\nname = \"A\"\n[[profiles]]\nname = 3\n[[profiles]]\nname = \"C\"\ntmux = \"control\"\n").unwrap();
        let read = profiles(&doc).unwrap();
        assert_eq!(read.len(), 3);
        assert_eq!(read[0].0.as_deref(), Some("A"));
        assert_eq!(read[0].1.as_ref().unwrap().name, "A");
        assert_eq!(read[1].0, None);
        assert!(read[1].1.is_err());
        // A removed tmux key doesn't make the profile unreadable.
        assert_eq!(read[2].1.as_ref().unwrap().name, "C");
        let inline = parse("profiles = [{ name = \"X\" }, { name = \"Y\", args = [\"-l\"] }]\n").unwrap();
        assert_eq!(names_of(&inline), ["X", "Y"]);
        assert!(profiles(&parse("").unwrap()).unwrap().is_empty());
    }

    /// A blank `name` key is no name, in the read and in the check before
    /// a write.
    #[test]
    fn a_blank_profile_name_is_none() {
        let mut doc = parse("[[profiles]]\nname = \"  \"\ncwd = \"~\"\n[[profiles]]\nname = \"B\"\n").unwrap();
        let read = profiles(&doc).unwrap();
        assert_eq!((read[0].0.as_deref(), read[1].0.as_deref()), (None, Some("B")));
        let blank = ProfileRef { index: 0, name: None };
        let profile = Profile { name: "A".into(), ..Default::default() };
        upsert_profile(&mut doc, Some(&blank), None, &profile).unwrap();
        assert_eq!(names_of(&doc), ["A", "B"]);
        let stale = ProfileRef { index: 0, name: None };
        assert_eq!(upsert_profile(&mut doc, Some(&stale), None, &profile), Err(PROFILES_CHANGED.to_string()));
    }

    #[test]
    fn document_in_reads_a_missing_file_as_empty() {
        let path = Path::new("/c/config.toml");
        assert_eq!(document_in(path, &Ok(None)).unwrap().to_string(), "");
        assert_eq!(document_in(path, &Ok(Some("a = 1\n".into()))).unwrap().to_string(), "a = 1\n");
        let broken = document_in(path, &Ok(Some("[oops\n".into()))).unwrap_err();
        assert!(broken.starts_with("/c/config.toml isn't valid TOML: "), "{broken}");
        assert_eq!(document_in(path, &Err("reading /c/config.toml: denied".into())).unwrap_err(), "reading /c/config.toml: denied");
    }

    #[test]
    fn upsert_keeps_comments_and_removes_blanks() {
        let mut doc = parse("# top\n\n# the shell\n[[profiles]]\nname = \"Shell\"\ncwd = \"~\" # home\ntheme = \"mine\"\n\n[[profiles]]\nname = \"Work\"\n").unwrap();
        let mut p = Profile { name: "Shell".into(), cwd: Some("~/src".into()), font_size: Some(13.3), ..Default::default() };
        p.args = vec!["-l".into()];
        p.env.insert("PAGER".into(), "less -R".into());
        upsert_profile(&mut doc, Some(&shell_ref()), None, &p).unwrap();
        let text = doc.to_string();
        assert!(text.starts_with("# top\n\n# the shell\n[[profiles]]\nname = \"Shell\"\ncwd = \"~/src\" # home\n"), "{text}");
        assert!(!text.contains("theme"), "{text}");
        assert!(text.contains("font_size = 13.3\n"), "{text}");
        assert!(text.contains("args = [\"-l\"]\n"), "{text}");
        assert!(text.contains("env = { PAGER = \"less -R\" }\n"), "{text}");
        let config = reparse(&doc);
        assert_eq!(config.profiles[0].cwd.as_deref(), Some("~/src"));
        assert_eq!(config.profiles[1].name, "Work");
    }

    /// 2.2: a profile's `remote` is written as the remote's name, kept as
    /// it is when the profile is saved again, and removed when it has none.
    #[test]
    fn a_profile_writes_its_remote_as_a_name() {
        let mut doc = parse("[remotes.A8]\ntype = \"ssh\"\nhost = \"A8\"\n[[profiles]]\nname = \"Shell\"\n").unwrap();
        let profile = Profile { name: "Remote copy".into(), remote: Some(RemoteRef::Named("A8".into())), ..Default::default() };
        upsert_profile(&mut doc, None, None, &profile).unwrap();
        assert!(doc.to_string().contains("remote = \"A8\"\n"), "{doc}");
        assert_eq!(reparse(&doc).profiles[1].remote, profile.remote);
        // Saved again, the name stays.
        let at = ProfileRef { index: 1, name: Some("Remote copy".into()) };
        let read = reparse(&doc).profiles[1].clone();
        upsert_profile(&mut doc, Some(&at), None, &read).unwrap();
        assert_eq!(reparse(&doc).profiles[1].remote, profile.remote);
        // Another name, then none.
        let other = Profile { remote: Some(RemoteRef::Named("lab".into())), ..read.clone() };
        upsert_profile(&mut doc, Some(&at), None, &other).unwrap();
        assert!(doc.to_string().contains("remote = \"lab\"\n"), "{doc}");
        let local = Profile { remote: None, ..read };
        upsert_profile(&mut doc, Some(&at), None, &local).unwrap();
        assert!(!doc.to_string().contains("remote = "), "{doc}");
    }

    /// 2.2: an inline `remote = { .. }` table is left as the file has it
    /// when its profile is saved: the dialog writes no table, and drops none.
    #[test]
    fn a_profile_saved_with_an_inline_remote_table_keeps_it() {
        let text = "[[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Old\"\nremote = { type = \"ssh\", host = \"A8\" }\n";
        let mut doc = parse(text).unwrap();
        let read = reparse(&doc).profiles[1].clone();
        assert_eq!(read.remote, Some(RemoteRef::Table));
        let at = ProfileRef { index: 1, name: Some("Old".into()) };
        let edited = Profile { cwd: Some("~/src".into()), ..read };
        upsert_profile(&mut doc, Some(&at), None, &edited).unwrap();
        let saved = doc.to_string();
        assert!(saved.contains("remote = { type = \"ssh\", host = \"A8\" }"), "{saved}");
        assert!(saved.contains("cwd = \"~/src\""), "{saved}");
    }

    fn ssh_remote() -> Remote {
        Remote::new(RemoteTarget::Ssh {
            host: "A8".into(),
            user: Some("dev".into()),
            port: Some(2222),
            identity_file: Some("~/.ssh/work".into()),
            ssh_args: vec!["-o".into(), "BatchMode=yes".into()],
        })
    }

    /// 2.1: a new remote's table reads back as written, both kinds, with
    /// `connect_at_launch` only when on and `attachments_dir` when set.
    #[test]
    fn a_remote_is_written_and_reads_back() {
        let container = Remote {
            target: RemoteTarget::Container { engine: "podman".into(), container: "devbox".into(), user: Some("dev".into()) },
            connect_at_launch: true,
            attachments_dir: Some("~/att".into()),
            cwd: Some("/srv/app".into()),
            secrets: Default::default(),
        };
        for remote in [ssh_remote(), container, Remote::new(RemoteTarget::Container { engine: "docker".into(), container: "c".into(), user: None })] {
            let mut doc = parse("[[profiles]]\nname = \"Shell\"\n").unwrap();
            upsert_remote(&mut doc, "lab", &remote);
            let text = doc.to_string();
            assert_eq!(reparse(&doc).remotes.get("lab"), Some(&remote), "{text}");
            assert_eq!(text.contains("connect_at_launch = true"), remote.connect_at_launch, "{text}");
            assert!(!text.contains("connect_at_launch = false"), "{text}");
            assert_eq!(text.contains("cwd = \"/srv/app\""), remote.cwd.is_some(), "{text}");
            assert!(text.contains("[remotes.lab]\ntype = "), "type first: {text}");
        }
    }

    /// 2.1: saving a remote again keeps its place and comments, removes a
    /// blank key and the keys of the kind it left, and turning
    /// `connect_at_launch` off removes the key.
    #[test]
    fn saving_a_remote_keeps_its_place_and_drops_what_it_no_longer_has() {
        let text = "[remotes.first]\ntype = \"ssh\"\nhost = \"one\"\n\n# the lab\n[remotes.lab]\ntype = \"ssh\" # how\nhost = \"A8\"\n\
                    port = 2222\nconnect_at_launch = true\nattachments_dir = \"/srv/att\"\n\n[[profiles]]\nname = \"Shell\"\n";
        let mut doc = parse(text).unwrap();
        let mut remote = reparse(&doc).remotes.get("lab").cloned().unwrap();
        remote.connect_at_launch = false;
        remote.attachments_dir = None;
        remote.target = RemoteTarget::Ssh { host: "A8".into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() };
        upsert_remote(&mut doc, "lab", &remote);
        let saved = doc.to_string();
        assert_eq!(
            saved,
            "[remotes.first]\ntype = \"ssh\"\nhost = \"one\"\n\n# the lab\n[remotes.lab]\ntype = \"ssh\" # how\nhost = \"A8\"\n\n[[profiles]]\nname = \"Shell\"\n"
        );
        // Another kind: the ssh keys go.
        let container = Remote::new(RemoteTarget::Container { engine: "docker".into(), container: "box".into(), user: None });
        upsert_remote(&mut doc, "lab", &container);
        let swapped = doc.to_string();
        assert!(!swapped.contains("host = \"A8\""), "{swapped}");
        assert_eq!(reparse(&doc).remotes.get("lab"), Some(&container));
    }

    /// 2.1: a rename moves the table and rewrites each profile that names
    /// it, in either spelling of `[[profiles]]`; the others are untouched;
    /// a name already taken is refused.
    #[test]
    fn renaming_a_remote_rewrites_the_profiles_that_name_it() {
        let text = "[remotes.lab]\ntype = \"ssh\"\nhost = \"A8\"\n[remotes.box]\ntype = \"container\"\ncontainer = \"b\"\n\
                    [[profiles]]\nname = \"Shell\"\n[[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n\
                    [[profiles]]\nname = \"Box\"\nremote = \"box\"\n";
        let mut doc = parse(text).unwrap();
        let edit = ConfigEdit::SaveRemote { original: Some("lab".into()), name: "A8".into(), remote: reparse(&doc).remotes["lab"].clone() };
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        let config = reparse(&doc);
        assert!(config.remotes.contains_key("A8") && !config.remotes.contains_key("lab"));
        assert_eq!(config.profiles[1].remote, Some(RemoteRef::Named("A8".into())));
        assert_eq!(config.profiles[2].remote, Some(RemoteRef::Named("box".into())));
        let taken = ConfigEdit::SaveRemote { original: Some("A8".into()), name: "box".into(), remote: ssh_remote() };
        assert!(taken.apply(&mut doc).unwrap_err().contains("already exists"));
        let mut inline = parse("[remotes.lab]\ntype = \"ssh\"\nhost = \"A8\"\n[[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n").unwrap();
        rename_remote(&mut inline, "lab", "dev").unwrap();
        assert_eq!(reparse(&inline).profiles[0].remote, Some(RemoteRef::Named("dev".into())));
    }

    /// 2.1: a remote that a profile names can't be deleted; one nothing
    /// names goes, and the other tables stay.
    #[test]
    fn a_remote_in_use_is_not_deleted() {
        let text = "[remotes.lab]\ntype = \"ssh\"\nhost = \"A8\"\n[remotes.spare]\ntype = \"ssh\"\nhost = \"B9\"\n\
                    [[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n[[profiles]]\nname = \"Lab 2\"\nremote = \"lab\"\n[[profiles]]\nname = \"Shell\"\n";
        let mut doc = parse(text).unwrap();
        let before = doc.to_string();
        let err = ConfigEdit::DeleteRemote { name: "lab".into() }.apply(&mut doc).unwrap_err();
        assert!(err.contains("\"lab\" is used by profile \"Lab\", profile \"Lab 2\""), "{err}");
        assert_eq!(doc.to_string(), before, "nothing written");
        assert_eq!(remote_users(&doc, "lab").len(), 2);
        assert_eq!(ConfigEdit::DeleteRemote { name: "spare".into() }.apply(&mut doc), Ok(Applied::Done));
        let config = reparse(&doc);
        assert_eq!(config.remotes.keys().map(crate::config::RemoteName::as_str).collect::<Vec<_>>(), ["lab"]);
        assert!(ConfigEdit::DeleteRemote { name: "gone".into() }.apply(&mut doc).is_err());
    }

    /// 2.3: the remotes are read one by one, so a bad one is an error
    /// of its own and the rest still read; none is an empty list.
    #[test]
    fn remotes_are_read_one_by_one() {
        let doc = parse("[remotes.good]\ntype = \"ssh\"\nhost = \"A8\"\n[remotes.bad]\ntype = \"carrier-pigeon\"\n[remotes.empty]\n").unwrap();
        let read = named_remotes(&doc).unwrap();
        let names: Vec<&str> = read.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["bad", "empty", "good"]);
        assert!(read[0].1.is_err() && read[1].1.is_err() && read[2].1.is_ok(), "{read:?}");
        assert_eq!(named_remotes(&parse("").unwrap()), Ok(Vec::new()));
        assert_eq!(named_remotes(&parse("remotes = 3\n").unwrap()), Err(Shape::NotATable("remotes")));
    }

    #[test]
    fn saving_a_profile_removes_the_old_tmux_keys() {
        let text = "# top\ntmux_session_end = \"ask\" # old\n\n# the work profile\n[[profiles]]\nname = \"T\" # mine\n\
                    tmux = \"plain\"\ntmux_session = \"s\"\ncommand = \"/bin/zsh\" # zsh\ntmux_args = [\"-L\", \"x\"]\n\n\
                    [[profiles]]\nname = \"U\"\ntmux = \"control\"\n";
        let mut doc = parse(text).unwrap();
        let p = reparse(&doc).profiles[0].clone();
        upsert_profile(&mut doc, Some(&ProfileRef { index: 0, name: Some("T".into()) }), None, &p).unwrap();
        // Only the saved profile is cleaned; the top-level key is left alone.
        assert_eq!(
            doc.to_string(),
            "# top\ntmux_session_end = \"ask\" # old\n\n# the work profile\n[[profiles]]\nname = \"T\" # mine\n\
             command = \"/bin/zsh\" # zsh\n\n[[profiles]]\nname = \"U\"\ntmux = \"control\"\n"
        );
        // The inline form too.
        let mut inline = parse("profiles = [{ name = \"X\", tmux = \"plain\", tmux_args = [] }]\n").unwrap();
        upsert_profile(&mut inline, Some(&ProfileRef { index: 0, name: Some("X".into()) }), None, &Profile { name: "X".into(), ..Default::default() }).unwrap();
        assert!(!inline.to_string().contains("tmux"), "{inline}");
        assert_eq!(names_of(&inline), ["X"]);
    }

    #[test]
    fn writes_leave_the_old_tmux_session_end_alone() {
        let text = "theme = \"a\"\ntmux_session_end = \"new_tab\" # old\n";
        let mut doc = parse(text).unwrap();
        set_global_theme(&mut doc, "b");
        assert_eq!(doc.to_string(), "theme = \"b\"\ntmux_session_end = \"new_tab\" # old\n");
        upsert_profile(&mut doc, None, None, &Profile { name: "Work".into(), ..Default::default() }).unwrap();
        assert!(doc.to_string().contains("tmux_session_end = \"new_tab\" # old\n"), "{doc}");
    }

    #[test]
    fn new_profiles_go_last() {
        let mut doc = doc();
        // Nothing writes the removed tmux settings, whatever the profile holds.
        let p = Profile { name: "New".into(), removed_tmux: Some("control".into()), ..Default::default() };
        upsert_profile(&mut doc, None, None, &p).unwrap();
        assert_eq!(names_of(&doc), ["Shell", "Work", "New"]);
        let text = doc.to_string();
        assert!(text.contains("[[profiles]]\nname = \"New\"\n"), "{text}");
        assert!(!text.contains("tmux"), "{text}");
        assert!(text.find("name = \"New\"").unwrap() < text.find("[themes.mine]").unwrap(), "{text}");
        // The inline form too.
        let mut inline = parse("profiles = [{ name = \"X\" }]\n").unwrap();
        upsert_profile(&mut inline, None, None, &p).unwrap();
        assert_eq!(names_of(&inline), ["X", "New"]);
    }

    #[test]
    fn first_profile_on_an_empty_config_keeps_shell() {
        let mut doc = parse("# nothing yet\ntheme = \"mine\"\n").unwrap();
        upsert_profile(&mut doc, None, None, &Profile { name: "Work".into(), ..Default::default() }).unwrap();
        assert_eq!(names_of(&doc), ["Shell", "Work"]);
        // Editing the implicit Shell writes it out.
        let mut doc = parse("").unwrap();
        let p = Profile { name: "Shell".into(), cwd: Some("~".into()), ..Default::default() };
        upsert_profile(&mut doc, Some(&shell_ref()), None, &p).unwrap();
        assert_eq!(doc.to_string(), "[[profiles]]\nname = \"Shell\"\ncwd = \"~\"\n");
    }

    #[test]
    fn stale_references_are_refused() {
        let mut doc = doc();
        let p = Profile { name: "X".into(), ..Default::default() };
        let stale = ProfileRef { index: 1, name: Some("Shell".into()) };
        let before = doc.to_string();
        assert!(upsert_profile(&mut doc, Some(&stale), None, &p).unwrap_err().contains("reopen"));
        assert!(upsert_profile(&mut doc, Some(&ProfileRef { index: 5, name: None }), None, &p).is_err());
        assert!(delete_profile(&mut doc, &stale, "Shell").is_err());
        assert!(move_profile(&mut doc, &stale, true).is_err());
        assert_eq!(doc.to_string(), before);
        // A profile without a name is matched by its missing name.
        let mut doc = parse("[[profiles]]\ncwd = \"~\"\n").unwrap();
        upsert_profile(&mut doc, Some(&ProfileRef { index: 0, name: None }), None, &Profile { name: "Profile 1".into(), ..Default::default() }).unwrap();
        assert_eq!(names_of(&doc), ["Profile 1"]);
    }

    #[test]
    fn renaming_updates_the_default() {
        let mut doc = parse("default_profile = \"work\" # mine\n[[profiles]]\nname = \"Work\"\n").unwrap();
        rename_default_profile(&mut doc, "Work", "Job");
        assert_eq!(doc.to_string(), "default_profile = \"Job\" # mine\n[[profiles]]\nname = \"Work\"\n");
        rename_default_profile(&mut doc, "Other", "X");
        assert!(doc.to_string().contains("\"Job\""));
        set_default_profile(&mut doc, "Work");
        assert!(doc.to_string().starts_with("default_profile = \"Work\" # mine\n"));
    }

    #[test]
    fn deleting_profiles() {
        let mut doc = doc();
        // Shell is the default (SAMPLE says "Shell").
        delete_profile(&mut doc, &shell_ref(), "Shell").unwrap();
        assert_eq!(names_of(&doc), ["Work"]);
        assert!(doc.get("default_profile").is_none());
        assert!(doc.to_string().contains("# Pick a theme."));
        assert!(doc.to_string().starts_with("# My config\n"), "{doc}");
        let mut last = parse("# top\ndefault_profile = \"b\"\n[[profiles]]\nname = \"a\"\n[[profiles]]\nname = \"b\"\n").unwrap();
        delete_profile(&mut last, &ProfileRef { index: 1, name: Some("b".into()) }, "b").unwrap();
        assert_eq!(last.to_string(), "# top\n[[profiles]]\nname = \"a\"\n");
        let err = delete_profile(&mut doc, &ProfileRef { index: 0, name: Some("Work".into()) }, "Work").unwrap_err();
        assert!(err.contains("last profile"), "{err}");
        assert!(delete_profile(&mut parse("").unwrap(), &shell_ref(), "Shell").is_err());
        let mut inline = parse("profiles = [{ name = \"X\" }, { name = \"Y\" }]\n").unwrap();
        delete_profile(&mut inline, &ProfileRef { index: 0, name: Some("X".into()) }, "X").unwrap();
        assert_eq!(names_of(&inline), ["Y"]);
    }

    #[test]
    fn moving_profiles_keeps_their_comments() {
        let mut doc = parse("[[profiles]]\nname = \"A\"\n\n# about B\n[[profiles]]\nname = \"B\"\n\n[keybindings]\n").unwrap();
        let ix = move_profile(&mut doc, &ProfileRef { index: 1, name: Some("B".into()) }, true).unwrap();
        assert_eq!(ix, 0);
        assert_eq!(doc.to_string(), "\n# about B\n[[profiles]]\nname = \"B\"\n[[profiles]]\nname = \"A\"\n\n[keybindings]\n");
        // At the ends nothing moves.
        assert_eq!(move_profile(&mut doc, &ProfileRef { index: 0, name: Some("B".into()) }, true).unwrap(), 0);
        let mut inline = parse("profiles = [{ name = \"X\" }, { name = \"Y\" }]\n").unwrap();
        move_profile(&mut inline, &ProfileRef { index: 0, name: Some("X".into()) }, false).unwrap();
        assert_eq!(inline.to_string(), "profiles = [{ name = \"Y\" }, { name = \"X\" }]\n");
    }

    #[test]
    fn moving_up_and_back_round_trips_the_default_config() {
        // The default config has one profile: add a second after it.
        let text = DEFAULT_CONFIG.replace("# font_size = 13\n", "# font_size = 13\n\n[[profiles]]\nname = \"Work\"\n");
        let mut doc = parse(&text).unwrap();
        let work = ProfileRef { index: 1, name: Some("Work".into()) };
        assert_eq!(move_profile(&mut doc, &work, true).unwrap(), 0);
        assert_eq!(names_of(&doc), ["Work", "Shell"]);
        move_profile(&mut doc, &ProfileRef { index: 0, name: Some("Work".into()) }, false).unwrap();
        assert_eq!(doc.to_string(), text);
    }

    #[test]
    fn choosing_a_ui_font_adds_the_table_after_font_and_keeps_comments() {
        let mut doc = parse(DEFAULT_CONFIG).unwrap();
        set_font_family(&mut doc, UI_FONT_TABLE, Some("Inter"));
        let text = doc.to_string();
        let config = reparse(&doc);
        assert_eq!(config.ui_font.family, ["Inter"]);
        assert_eq!(config.font, crate::config::Config::parse(DEFAULT_CONFIG).unwrap().config.font);
        assert!(text.contains("line_height = 1.25\n\n[ui_font]\nfamily = [\"Inter\"]\n"), "{text}");
        // Every comment of the default config is still there.
        for line in DEFAULT_CONFIG.lines().filter(|l| l.starts_with('#')) {
            assert!(text.contains(line), "lost {line:?}");
        }
        // A config without [font] gets [ui_font] at its end.
        let mut doc = parse(SAMPLE).unwrap();
        set_font_family(&mut doc, UI_FONT_TABLE, Some("Inter"));
        assert_eq!(doc.to_string(), format!("{SAMPLE}\n[ui_font]\nfamily = [\"Inter\"]\n"));
    }

    #[test]
    fn choosing_a_listed_fallback_moves_it_to_the_front() {
        let mut doc = parse("[font]\n# Mine.\nfamily = [\"JetBrains Mono\", \"Cascadia Mono\", \"Consolas\"] # in order\nsize = 13\n").unwrap();
        set_font_family(&mut doc, FONT_TABLE, Some("consolas"));
        assert_eq!(
            doc.to_string(),
            "[font]\n# Mine.\nfamily = [\"consolas\", \"JetBrains Mono\", \"Cascadia Mono\"] # in order\nsize = 13\n"
        );
        set_font_family(&mut doc, FONT_TABLE, Some("Cascadia Mono"));
        assert_eq!(reparse(&doc).font.family, ["Cascadia Mono", "consolas", "JetBrains Mono"]);
        // A family not in the list goes in front of all of it.
        let mut doc = parse("[font]\nfamily = [\"JetBrains Mono\", \"Cascadia Mono\"]\n").unwrap();
        set_font_family(&mut doc, FONT_TABLE, Some("Consolas"));
        assert_eq!(reparse(&doc).font.family, ["Consolas", "JetBrains Mono", "Cascadia Mono"]);
    }

    #[test]
    fn default_removes_family_and_an_emptied_table() {
        // The comment above `family` goes to the next key.
        let mut doc = parse(DEFAULT_CONFIG).unwrap();
        set_font_family(&mut doc, FONT_TABLE, None);
        let text = doc.to_string();
        assert!(text.contains("[font]\n# First installed family wins.\nsize = 14\nline_height = 1.25\n"), "{text}");
        assert_eq!(reparse(&doc).font.family, crate::config::FontConfig::default().family);

        // An emptied table goes, with nothing else changed.
        let mut doc = parse(SAMPLE).unwrap();
        set_font_family(&mut doc, UI_FONT_TABLE, Some("Inter"));
        set_font_family(&mut doc, UI_FONT_TABLE, None);
        assert_eq!(doc.to_string(), SAMPLE);
        // Nothing to remove: nothing changes.
        set_font_family(&mut doc, UI_FONT_TABLE, None);
        assert_eq!(doc.to_string(), SAMPLE);

        // A table with comments stays, empty, and keeps them.
        let mut doc = parse("theme = \"x\"\n\n# My chrome font.\n[ui_font]\nfamily = [\"Inter\"]\n").unwrap();
        set_font_family(&mut doc, UI_FONT_TABLE, None);
        assert_eq!(doc.to_string(), "theme = \"x\"\n\n# My chrome font.\n[ui_font]\n");
        // A comment above the last key, with none after it to take it, goes
        // above the header.
        let mut doc = parse("[font]\nsize = 13\n# Mine.\nfamily = [\"Iosevka\"]\n").unwrap();
        set_font_family(&mut doc, FONT_TABLE, None);
        assert_eq!(doc.to_string(), "# Mine.\n[font]\nsize = 13\n");
        // Dotted keys work too.
        let mut doc = parse("ui_font.family = [\"Inter\"]\nfont.size = 13\n").unwrap();
        set_font_family(&mut doc, UI_FONT_TABLE, None);
        assert_eq!(doc.to_string(), "font.size = 13\n");
    }

    #[test]
    fn font_numbers_keep_comments_and_drop_needless_fractions() {
        let mut doc = parse(DEFAULT_CONFIG).unwrap();
        set_font_number(&mut doc, "size", 20.0);
        set_font_number(&mut doc, "line_height", 1.3);
        let text = doc.to_string();
        assert!(text.contains("size = 20\nline_height = 1.3\n"), "{text}");
        assert_eq!(text, DEFAULT_CONFIG.replace("size = 14\nline_height = 1.25\n", "size = 20\nline_height = 1.3\n"));
        let config = reparse(&doc);
        assert_eq!((config.font.size, config.font.line_height), (20.0, 1.3));
        // A trailing comment stays; a missing table is made.
        let mut doc = parse("[font]\nsize = 13 # big enough\n").unwrap();
        set_font_number(&mut doc, "size", 12.5);
        assert_eq!(doc.to_string(), "[font]\nsize = 12.5 # big enough\n");
        let mut doc = parse("theme = \"x\"\n").unwrap();
        set_font_number(&mut doc, "line_height", 1.0);
        assert_eq!(doc.to_string(), "theme = \"x\"\n\n[font]\nline_height = 1\n");
    }

    // ---- ConfigEdit ----

    /// `edit` applied to SAMPLE, and the text it leaves.
    fn applied(edit: &ConfigEdit) -> (Result<Applied, String>, String) {
        let mut doc = doc();
        let result = edit.apply(&mut doc);
        (result, doc.to_string())
    }

    #[test]
    fn edit_sets_the_global_theme() {
        let (result, text) = applied(&ConfigEdit::SetGlobalTheme { name: "tokyo-night".into() });
        assert_eq!(result, Ok(Applied::Done));
        assert_eq!(text, SAMPLE.replace(r#"theme = "mine" # the one"#, r#"theme = "tokyo-night" # the one"#));
    }

    #[test]
    fn edit_saves_a_theme_renaming_it_first() {
        let theme = builtin_theme("gruvbox-dark").unwrap();
        // Under its own name: written in place.
        let (result, text) =
            applied(&ConfigEdit::SaveTheme { original: Some("mine".into()), name: "mine".into(), theme: theme.clone() });
        assert_eq!(result, Ok(Applied::Done));
        assert!(text.contains("# A dark one.\n[themes.mine]\nbackground = \"#282828\" # pure black\n"), "{text}");
        // Renamed: every reference follows.
        let (result, text) =
            applied(&ConfigEdit::SaveTheme { original: Some("mine".into()), name: "ours".into(), theme: theme.clone() });
        assert_eq!(result, Ok(Applied::Done));
        assert!(!text.contains("mine") && text.contains("[themes.ours]"), "{text}");
        assert!(text.contains("name = \"Work\"\ntheme = \"ours\""), "{text}");
        // A new theme, and a rename onto a taken name refused.
        let (_, text) = applied(&ConfigEdit::SaveTheme { original: None, name: "new".into(), theme: theme.clone() });
        assert!(text.contains("[themes.new]") && text.contains("[themes.mine]"), "{text}");
        let refused = ConfigEdit::SaveTheme { original: Some("mine".into()), name: "broken".into(), theme };
        assert!(applied(&refused).0.unwrap_err().contains("already exists"));
    }

    #[test]
    fn edit_deletes_a_theme_only_when_unused() {
        let (result, text) = applied(&ConfigEdit::DeleteTheme { name: "broken".into() });
        assert_eq!(result, Ok(Applied::Done));
        assert!(!text.contains("broken"), "{text}");
        let (result, _) = applied(&ConfigEdit::DeleteTheme { name: "mine".into() });
        assert!(result.unwrap_err().contains("in use by"));
    }

    #[test]
    fn edit_saves_a_profile_and_changes_the_default() {
        let work = ProfileRef { index: 1, name: Some("Work".into()) };
        let profile = Profile { name: "Job".into(), cwd: Some("~".into()), ..Default::default() };
        // Renamed: the default follows only when it named the old name.
        let rename = DefaultChange::Rename { old: "Shell".into(), new: "Job".into() };
        let edit = ConfigEdit::SaveProfile { opened: None, at: Some(shell_ref()), profile: profile.clone(), default: rename };
        let (result, text) = applied(&edit);
        assert_eq!(result, Ok(Applied::Done));
        assert!(text.starts_with("# My config\ndefault_profile = \"Job\"\n"), "{text}");
        let rename = DefaultChange::Rename { old: "Work".into(), new: "Job".into() };
        let (_, text) = applied(&ConfigEdit::SaveProfile { opened: None, at: Some(work.clone()), profile: profile.clone(), default: rename });
        assert!(text.starts_with("# My config\ndefault_profile = \"Shell\"\n"), "{text}");
        assert!(text.contains("[[profiles]]\nname = \"Job\"\ncwd = \"~\"\n"), "{text}");
        // Made the default; kept; new.
        let set = DefaultChange::Set("Job".into());
        let (_, text) = applied(&ConfigEdit::SaveProfile { opened: None, at: Some(work.clone()), profile: profile.clone(), default: set });
        assert!(text.starts_with("# My config\ndefault_profile = \"Job\"\n"), "{text}");
        let keep = ConfigEdit::SaveProfile { opened: None, at: None, profile, default: DefaultChange::Keep };
        let (result, text) = applied(&keep);
        assert_eq!(result, Ok(Applied::Done));
        assert!(text.starts_with("# My config\ndefault_profile = \"Shell\"\n"), "{text}");
        let mut doc = doc();
        keep.apply(&mut doc).unwrap();
        assert_eq!(names_of(&doc), ["Shell", "Work", "Job"]);
        // A stale reference is refused.
        let stale = ConfigEdit::SaveProfile {
            opened: None,
            at: Some(ProfileRef { index: 1, name: Some("Shell".into()) }),
            profile: Profile { name: "X".into(), ..Default::default() },
            default: DefaultChange::Keep,
        };
        assert!(applied(&stale).0.unwrap_err().contains("reopen"));
    }

    #[test]
    fn edit_deletes_a_profile() {
        let edit = ConfigEdit::DeleteProfile { at: ProfileRef { index: 1, name: Some("Work".into()) }, name: "Work".into() };
        let mut doc = doc();
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        assert_eq!(names_of(&doc), ["Shell"]);
        // The last one can't go.
        assert!(edit.apply(&mut parse("[[profiles]]\nname = \"Work\"\n").unwrap()).unwrap_err().contains("last profile"));
    }

    #[test]
    fn edit_moves_a_profile_and_says_where() {
        let mut doc = doc();
        let up = ConfigEdit::MoveProfile { at: ProfileRef { index: 1, name: Some("Work".into()) }, up: true };
        assert_eq!(up.apply(&mut doc), Ok(Applied::MovedTo(0)));
        assert_eq!(names_of(&doc), ["Work", "Shell"]);
        let edge = ConfigEdit::MoveProfile { at: ProfileRef { index: 0, name: Some("Work".into()) }, up: true };
        assert_eq!(edge.apply(&mut doc), Ok(Applied::MovedTo(0)));
    }

    #[test]
    fn edit_sets_the_fonts_in_order() {
        let mut doc = parse(DEFAULT_CONFIG).unwrap();
        let edit = ConfigEdit::SetFonts(vec![
            FontChange::TerminalFamily(Some("Consolas".into())),
            FontChange::Size(20.0),
            FontChange::LineHeight(1.3),
            FontChange::UiFamily(Some("Inter".into())),
        ]);
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        let config = reparse(&doc);
        assert_eq!(config.font.family[0], "Consolas");
        assert_eq!((config.font.size, config.font.line_height), (20.0, 1.3));
        assert_eq!(config.ui_font.family, ["Inter"]);
        // "Default" removes the lists.
        let back = ConfigEdit::SetFonts(vec![FontChange::TerminalFamily(None), FontChange::UiFamily(None)]);
        back.apply(&mut doc).unwrap();
        let config = reparse(&doc);
        assert_eq!(config.font.family, crate::config::FontConfig::default().family);
        assert!(config.ui_font.family.is_empty());
    }

    // ---- clipboard ----

    fn clipboard(copy_on_select: bool, right_click: RightClick) -> ClipboardValues {
        ClipboardValues { copy_on_select, right_click }
    }

    /// The two keys are read from the file whatever else is wrong in it; a
    /// missing one takes its default, as a load does.
    #[test]
    fn clipboard_values_are_read_past_errors_elsewhere() {
        let doc = parse("bogus = 1\ntheme = 7\ncopy_on_select = true\nright_click = \"paste\"\n").unwrap();
        assert_eq!(clipboard_values(&doc), (clipboard(true, RightClick::Paste), Vec::new()));
        let doc = parse("copy_on_select = true\n").unwrap();
        assert_eq!(clipboard_values(&doc), (clipboard(true, RightClick::Nothing), Vec::new()));
        assert_eq!(clipboard_values(&parse("").unwrap()).0, ClipboardValues::default());
        assert_eq!(ClipboardValues::default(), clipboard(false, RightClick::Nothing));
        // A key inside a table isn't the top-level one.
        let doc = parse("[font]\ncopy_on_select = true\n").unwrap();
        assert_eq!(clipboard_values(&doc).0, ClipboardValues::default());
    }

    /// A key set to a value of the wrong kind reads as its default, with a
    /// note naming the key and what it takes.
    #[test]
    fn a_wrongly_typed_clipboard_key_reads_as_its_default_with_a_note() {
        let doc = parse("copy_on_select = \"yes\"\nright_click = \"paste\"\n").unwrap();
        let (values, notes) = clipboard_values(&doc);
        assert_eq!(values, clipboard(false, RightClick::Paste));
        assert_eq!(notes, ["copy_on_select isn't true or false, so its switch shows off"]);
        for right_click in ["\"menu\"", "1", "true", "[\"paste\"]"] {
            let doc = parse(&format!("copy_on_select = true\nright_click = {right_click}\n")).unwrap();
            let (values, notes) = clipboard_values(&doc);
            assert_eq!(values, clipboard(true, RightClick::Nothing), "{right_click}");
            assert_eq!(notes, ["right_click isn't \"none\" or \"paste\", so its switch shows off"], "{right_click}");
        }
        let doc = parse("[copy_on_select]\nx = 1\n").unwrap();
        assert_eq!(clipboard_values(&doc).1.len(), 1);
    }

    /// A key the file lacks goes after its other top-level keys; the file's
    /// comments, order and tables stay as they were.
    #[test]
    fn clipboard_edits_keep_comments_and_order() {
        let (result, text) = applied(&ConfigEdit::SetClipboard(vec![ClipboardChange::RightClick(RightClick::Paste)]));
        assert_eq!(result, Ok(Applied::Done));
        assert_eq!(text, SAMPLE.replace("# the one I like\n", "# the one I like\nright_click = \"paste\"\n"));
        // Both, in the edit's order.
        let both = ConfigEdit::SetClipboard(vec![
            ClipboardChange::CopyOnSelect(true),
            ClipboardChange::RightClick(RightClick::Paste),
        ]);
        let (_, text) = applied(&both);
        assert_eq!(
            text,
            SAMPLE.replace("# the one I like\n", "# the one I like\ncopy_on_select = true\nright_click = \"paste\"\n")
        );
    }

    /// Only the keys an edit names are written; one the file has is written
    /// in its place, keeping its trailing comment.
    #[test]
    fn only_the_changed_clipboard_keys_are_written() {
        let text = "# mine\ncopy_on_select = false # off for now\n\n# what a right press does\nright_click = \"none\"\npadding = 6\n\n[font]\nsize = 13\n";
        let mut doc = parse(text).unwrap();
        ConfigEdit::SetClipboard(vec![ClipboardChange::CopyOnSelect(true)]).apply(&mut doc).unwrap();
        assert_eq!(doc.to_string(), text.replace("copy_on_select = false", "copy_on_select = true"));
        ConfigEdit::SetClipboard(vec![ClipboardChange::RightClick(RightClick::Paste)]).apply(&mut doc).unwrap();
        assert_eq!(
            doc.to_string(),
            text.replace("copy_on_select = false", "copy_on_select = true").replace("\"none\"", "\"paste\"")
        );
        // The default config has both keys: each is written where it is.
        let mut doc = parse(DEFAULT_CONFIG).unwrap();
        ConfigEdit::SetClipboard(vec![ClipboardChange::RightClick(RightClick::Paste)]).apply(&mut doc).unwrap();
        assert_eq!(doc.to_string(), DEFAULT_CONFIG.replace("right_click = \"none\"", "right_click = \"paste\""));
    }

    /// `right_click` is written as the word a load reads back.
    #[test]
    fn right_click_is_written_as_its_word() {
        for (value, word) in [(RightClick::Paste, "\"paste\""), (RightClick::Nothing, "\"none\"")] {
            let mut doc = parse("theme = \"x\"\n").unwrap();
            ConfigEdit::SetClipboard(vec![ClipboardChange::RightClick(value)]).apply(&mut doc).unwrap();
            assert_eq!(doc.to_string(), format!("theme = \"x\"\nright_click = {word}\n"));
            assert_eq!(reparse(&doc).right_click, value);
            assert_eq!(clipboard_values(&doc).0.right_click, value);
        }
        let mut doc = parse("theme = \"x\"\n").unwrap();
        ConfigEdit::SetClipboard(vec![ClipboardChange::CopyOnSelect(true)]).apply(&mut doc).unwrap();
        assert!(reparse(&doc).copy_on_select);
    }

    /// A key of the wrong kind stays as the file has it while the edit
    /// leaves its setting alone, and is replaced, comment kept, when it
    /// names it.
    #[test]
    fn a_wrongly_typed_clipboard_key_is_replaced_only_when_its_switch_changed() {
        let text = "copy_on_select = \"yes\" # typo\n";
        let mut doc = parse(text).unwrap();
        ConfigEdit::SetClipboard(vec![ClipboardChange::RightClick(RightClick::Paste)]).apply(&mut doc).unwrap();
        assert_eq!(doc.to_string(), format!("{text}right_click = \"paste\"\n"));
        ConfigEdit::SetClipboard(vec![ClipboardChange::CopyOnSelect(true)]).apply(&mut doc).unwrap();
        assert_eq!(doc.to_string(), "copy_on_select = true # typo\nright_click = \"paste\"\n");
        assert_eq!(clipboard_values(&doc), (clipboard(true, RightClick::Paste), Vec::new()));
    }

    /// What `save` writes, without a file: the default config when there is
    /// none, and nothing for malformed text or a failed edit.
    #[test]
    fn edited_text_is_what_save_writes() {
        let (text, ()) = edited(None, |doc| {
            set_global_theme(doc, "gruvbox-dark");
            Ok(())
        })
        .unwrap();
        assert_eq!(text, DEFAULT_CONFIG.replace("theme = \"brindle-dark\"", "theme = \"gruvbox-dark\""));
        let (text, moved) = edited(Some(SAMPLE), |doc| move_profile(doc, &shell_ref(), false)).unwrap();
        assert_eq!(moved, 1);
        assert_eq!(names_of(&parse(&text).unwrap()), ["Work", "Shell"]);
        assert!(edited(Some("[oops\n"), |_| Ok(())).unwrap_err().contains("not valid TOML"));
        assert!(edited(Some(SAMPLE), |doc| delete_theme(doc, "mine")).is_err());
    }

    // ---- agent profiles (agents-profiles 8.1, 8.2) ----

    /// An agent profile's table as a user writes it, comments included,
    /// which no edit the dialog makes may change but by moving it whole.
    const AGENT_TABLE: &str = r#"# The agent I use.
[[profiles]]
name = "Agent" # what the menu shows
type = "agent"
command = "agent-acp"  # on PATH
args = ["--acp", "--quiet"]
env = { AGENT_LOG = "debug" }
font_size = 15
"#;

    /// SAMPLE's shape with an agent profile between `Shell` and `Work`.
    fn agent_sample() -> String {
        format!(
            r##"# My config
default_profile = "Shell"
theme = "mine" # the one I like

[[profiles]]
name = "Shell"

{AGENT_TABLE}
[[profiles]]
name = "Work"
theme = "mine"

# A dark one.
[themes.mine]
background = "#000000" # pure black

[themes.broken]
background = "nope"
"##
        )
    }

    fn agent_ref() -> ProfileRef {
        ProfileRef { index: 1, name: Some("Agent".into()) }
    }

    fn work_ref() -> ProfileRef {
        ProfileRef { index: 2, name: Some("Work".into()) }
    }

    /// `settings-agent-profiles` 2.2: a save keeps the table's type. An
    /// agent save onto an agent table and a terminal save onto a terminal
    /// one (typed or not) are written; the other pairs, and an unknown type,
    /// are refused with the document untouched.
    #[test]
    fn a_save_must_match_the_tables_type() {
        let text = agent_sample();
        let terminal = Profile { name: "Agent".into(), command: Some("bash".into()), ..Default::default() };
        let agent = Profile { kind: ProfileKind::Agent, ..terminal.clone() };
        let mut doc = parse(&text).unwrap();
        let save = |at, profile: &Profile| ConfigEdit::SaveProfile {
            at: Some(at),
            opened: None,
            profile: profile.clone(),
            default: DefaultChange::Keep,
        };
        assert_eq!(save(agent_ref(), &terminal).apply(&mut doc), Err(PROFILE_TYPE_CHANGED.to_string()));
        assert_eq!(save(work_ref(), &agent).apply(&mut doc), Err(PROFILE_TYPE_CHANGED.to_string()));
        assert_eq!(doc.to_string(), text, "nothing written");
        assert_eq!(save(agent_ref(), &agent).apply(&mut doc), Ok(Applied::Done));
        let onto_work = Profile { name: "Work".into(), ..terminal };
        assert_eq!(save(work_ref(), &onto_work).apply(&mut doc), Ok(Applied::Done));
        // `type = "terminal"` is a terminal's table; another type is neither's.
        for (kind, ok) in [("terminal", true), ("other", false)] {
            let before = format!("[[profiles]]\nname = \"T\"\ntype = \"{kind}\"\n");
            let mut doc = parse(&before).unwrap();
            let at = ProfileRef { index: 0, name: Some("T".into()) };
            let edit = save(at, &Profile { name: "T".into(), ..Default::default() });
            assert_eq!(edit.apply(&mut doc).is_ok(), ok, "{kind}");
            assert_eq!(doc.to_string(), before);
        }
    }

    /// A hand-written agent table with a comment per option, a
    /// `[profiles.options]` sub-table and a remote.
    const RICH_AGENT: &str = r#"# The agent I use.
[[profiles]]
name = "Agent" # what the menu shows
type = "agent"
command = "agent-acp"  # on PATH
args = ["--acp", "--quiet"]
env = { A = "1", B = "2" } # two
remote = { type = "ssh", host = "box", attachments_dir = "~/att" }
font_size = 15

[profiles.options]
# fast mode
fast = true # speed
mode = "plan" # the mode
"#;

    fn opened_rich() -> Profile {
        crate::config::Config::parse(RICH_AGENT).unwrap().config.profiles.remove(0)
    }

    fn save_rich(opened: &Profile, profile: Profile) -> String {
        let mut doc = parse(RICH_AGENT).unwrap();
        let edit = ConfigEdit::SaveProfile {
            at: Some(ProfileRef { index: 0, name: Some("Agent".into()) }),
            opened: Some(opened.clone()),
            profile,
            default: DefaultChange::Keep,
        };
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        doc.to_string()
    }

    /// `settings-agent-profiles` 2.1: a save of one setting leaves the rest
    /// of a commented agent table byte for byte, as does one that changes
    /// nothing.
    #[test]
    fn a_save_writes_only_what_changed() {
        let opened = opened_rich();
        assert_eq!(save_rich(&opened, opened.clone()), RICH_AGENT);
        let sized = Profile { font_size: Some(16.0), ..opened.clone() };
        assert_eq!(save_rich(&opened, sized), RICH_AGENT.replace("font_size = 15", "font_size = 16.0"));
    }

    /// `agents-permission-rules` 5.1: a save, a rename, and a move leave a
    /// profile's permission rules and their comments with it.
    #[test]
    fn a_profile_keeps_its_permission_rules() {
        const RULES: &str = "
# what it may run
[[profiles.rules]]
name = \"tests\" # every day
decision = \"allow\"
when = 'runs(\"cargo test\")'

[[profiles.rules]]
decision = \"deny\"
when = 'mentions(\"rm\")' # never
";
        let text = format!("[[profiles]]\nname = \"Agent\"\ntype = \"agent\"\ncommand = \"agent-acp\"\n{RULES}\n[[profiles]]\nname = \"Shell\"\n");
        let mut doc = parse(&text).unwrap();
        // As the dialog reads it: rules don't make a profile unreadable.
        let opened = profiles(&doc).unwrap().remove(0).1.expect("it is read");
        assert_eq!(opened.rules.form().rules().len(), 2);
        let edit = ConfigEdit::SaveProfile {
            at: Some(ProfileRef { index: 0, name: Some("Agent".into()) }),
            opened: Some(opened.clone()),
            // As the editor makes one: it has no field for the rules.
            profile: Profile { name: "Renamed".into(), font_size: Some(16.0), rules: Default::default(), ..opened.clone() },
            default: DefaultChange::Keep,
        };
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        let saved = doc.to_string();
        assert!(saved.contains(RULES) && saved.contains("name = \"Renamed\""), "{saved}");

        let rules_of = |text: &str, name: &str| crate::config::Config::parse(text).unwrap().config.profile(name).unwrap().rules.form();
        assert_eq!(rules_of(&saved, "Renamed"), opened.rules.form());
        assert_eq!(move_profile(&mut doc, &ProfileRef { index: 0, name: Some("Renamed".into()) }, false), Ok(1));
        let moved = doc.to_string();
        assert_eq!(rules_of(&moved, "Renamed"), opened.rules.form(), "{moved}");
        assert!(rules_of(&moved, "Shell").rules().is_empty(), "{moved}");
        assert!(moved.contains(RULES.trim_end()), "{moved}");
        // And back, over a table between them that is no profile's.
        let mut doc = parse(&moved.replace("[[profiles]]\nname = \"Renamed\"", "[font]\nsize = 14\n\n[[profiles]]\nname = \"Renamed\"")).unwrap();
        assert_eq!(move_profile(&mut doc, &ProfileRef { index: 1, name: Some("Renamed".into()) }, true), Ok(0));
        let back = doc.to_string();
        assert_eq!(rules_of(&back, "Renamed"), opened.rules.form(), "{back}");
        assert!(rules_of(&back, "Shell").rules().is_empty() && reparse(&doc).font.size == 14.0, "{back}");
    }

    /// Nor do a moved profile's options go to its neighbour.
    #[test]
    fn a_moved_profile_takes_its_options_table_along() {
        let mut doc = parse(&format!("{RICH_AGENT}\n[[profiles]]\nname = \"Shell\"\n")).unwrap();
        assert_eq!(move_profile(&mut doc, &ProfileRef { index: 0, name: Some("Agent".into()) }, false), Ok(1));
        let config = reparse(&doc);
        assert_eq!(config.profiles.iter().map(|p| (p.name.as_str(), p.options.len())).collect::<Vec<_>>(), [("Shell", 0), ("Agent", 2)]);
    }

    /// `env` and `options` change entry by entry: the others keep their
    /// comments, a removed entry goes, a new one is added.
    #[test]
    fn env_and_options_change_entry_by_entry() {
        let opened = opened_rich();
        let mut changed = opened.clone();
        changed.options.insert("mode".into(), OptionSetting::Text("build".into()));
        changed.options.insert("extra".into(), OptionSetting::Flag(false));
        changed.env.remove("A");
        changed.env.insert("C".into(), "3".into());
        let written = save_rich(&opened, changed.clone());
        assert!(written.contains("fast = true # speed"), "{written}");
        assert!(written.contains("# fast mode"), "{written}");
        assert!(written.contains("mode = \"build\" # the mode"), "{written}");
        assert!(written.contains("extra = false"), "{written}");
        assert!(written.contains("# two"), "{written}");
        assert!(written.contains("remote = { type = \"ssh\", host = \"box\", attachments_dir = \"~/att\" }"), "{written}");
        let reread = crate::config::Config::parse(&written).unwrap().config.profiles.remove(0);
        assert_eq!((reread.options, reread.env), (changed.options, changed.env));
        let mut emptied = opened.clone();
        emptied.options.clear();
        let written = save_rich(&opened, emptied);
        assert!(!written.contains("fast") && !written.contains("[profiles.options]"), "{written}");
    }

    /// `terminals` is written only as `false`, and removed when turned on;
    /// a remote's `attachments_dir` is written with the target.
    #[test]
    fn terminals_and_attachments_are_written() {
        let opened = opened_rich();
        let mut off = opened.clone();
        off.set_terminals(Some(false));
        let written = save_rich(&opened, off.clone());
        assert!(written.contains("terminals = false"), "{written}");
        let mut on = off.clone();
        on.set_terminals(None);
        let mut doc = parse(&written).unwrap();
        let edit = ConfigEdit::SaveProfile {
            at: Some(ProfileRef { index: 0, name: Some("Agent".into()) }),
            opened: Some(off),
            profile: on,
            default: DefaultChange::Keep,
        };
        assert_eq!(edit.apply(&mut doc), Ok(Applied::Done));
        assert!(!doc.to_string().contains("terminals"), "{doc}");
    }

    /// `settings-agent-profiles` 2.1: a new agent profile's table.
    #[test]
    fn a_new_agent_profile_is_written_with_its_type_and_options() {
        let mut profile = Profile::with_kind(ProfileKind::Agent, "Fresh");
        profile.command = Some("agent".into());
        profile.args = vec!["--acp".into()];
        profile.options.insert("mode".into(), OptionSetting::Text("plan".into()));
        profile.options.insert("fast".into(), OptionSetting::Flag(true));
        profile.set_terminals(Some(false));
        let mut doc = parse("[[profiles]]\nname = \"Shell\"\n").unwrap();
        upsert_profile(&mut doc, None, None, &profile).unwrap();
        let text = doc.to_string();
        let name = text.find("name = \"Fresh\"").unwrap();
        assert!(text[name..].find("type = \"agent\"").is_some(), "type follows the name: {text}");
        let reread = crate::config::Config::parse(&text).unwrap().config;
        assert_eq!(reread.profiles[1], profile);
    }

    /// Which variant an edit is: the match has no `_ =>` arm, so a new
    /// variant must join the test below.
    fn variant(edit: &ConfigEdit) -> &'static str {
        match edit {
            ConfigEdit::SetGlobalTheme { .. } => "SetGlobalTheme",
            ConfigEdit::SaveTheme { .. } => "SaveTheme",
            ConfigEdit::DeleteTheme { .. } => "DeleteTheme",
            ConfigEdit::SaveRemote { .. } => "SaveRemote",
            ConfigEdit::DeleteRemote { .. } => "DeleteRemote",
            ConfigEdit::SaveProfile { .. } => "SaveProfile",
            ConfigEdit::DeleteProfile { .. } => "DeleteProfile",
            ConfigEdit::MoveProfile { .. } => "MoveProfile",
            ConfigEdit::SetFonts(_) => "SetFonts",
            ConfigEdit::SetClipboard(_) => "SetClipboard",
            ConfigEdit::SetGlobalSecret { .. } => "SetGlobalSecret",
            ConfigEdit::AddRule { .. } => "AddRule",
        }
    }

    /// Every edit the dialog makes leaves an agent profile's table byte for
    /// byte as it was, a reorder moving it whole.
    #[test]
    fn every_edit_keeps_an_agent_table_byte_for_byte() {
        let text = format!("{}\n[remotes.old]\ntype = \"ssh\"\nhost = \"old\"\n", agent_sample());
        let shell = ProfileRef { index: 0, name: Some("Shell".into()) };
        let theme = builtin_theme("gruvbox-dark").unwrap();
        let edits = [
            ConfigEdit::SetGlobalTheme { name: "tokyo-night".into() },
            ConfigEdit::SaveTheme { original: Some("mine".into()), name: "ours".into(), theme: theme.clone() },
            ConfigEdit::SaveTheme { original: None, name: "new".into(), theme },
            ConfigEdit::DeleteTheme { name: "broken".into() },
            ConfigEdit::SaveRemote { original: None, name: "new".into(), remote: ssh_remote() },
            ConfigEdit::SaveRemote { original: Some("old".into()), name: "older".into(), remote: ssh_remote() },
            ConfigEdit::DeleteRemote { name: "old".into() },
            ConfigEdit::SaveProfile {
                opened: None,
                at: Some(shell.clone()),
                profile: Profile { name: "Login".into(), cwd: Some("~".into()), ..Default::default() },
                default: DefaultChange::Rename { old: "Shell".into(), new: "Login".into() },
            },
            ConfigEdit::SaveProfile {
                opened: None,
                at: Some(work_ref()),
                profile: Profile { name: "Work".into(), font_size: Some(12.0), ..Default::default() },
                default: DefaultChange::Set("Work".into()),
            },
            ConfigEdit::SaveProfile {
                opened: None,
                at: None,
                profile: Profile { name: "New".into(), ..Default::default() },
                default: DefaultChange::Keep,
            },
            ConfigEdit::DeleteProfile { at: work_ref(), name: "Work".into() },
            ConfigEdit::DeleteProfile { at: shell.clone(), name: "Shell".into() },
            ConfigEdit::MoveProfile { at: agent_ref(), up: true },
            ConfigEdit::MoveProfile { at: agent_ref(), up: false },
            ConfigEdit::MoveProfile { at: shell, up: false },
            ConfigEdit::MoveProfile { at: work_ref(), up: true },
            ConfigEdit::SetFonts(vec![
                FontChange::TerminalFamily(Some("Consolas".into())),
                FontChange::Size(20.0),
                FontChange::LineHeight(1.3),
                FontChange::UiFamily(Some("Inter".into())),
            ]),
            ConfigEdit::SetClipboard(vec![
                ClipboardChange::CopyOnSelect(true),
                ClipboardChange::RightClick(RightClick::Paste),
            ]),
            ConfigEdit::SetGlobalSecret { name: "GITHUB_TOKEN".into(), on: true },
            ConfigEdit::AddRule { list: RulesOf::EveryAgent, rule: allow("true") },
            ConfigEdit::AddRule { list: RulesOf::Profile(agent_ref()), rule: allow("true") },
        ];
        let mut seen = std::collections::BTreeSet::new();
        for edit in &edits {
            seen.insert(variant(edit));
            let mut doc = parse(&text).unwrap();
            assert!(edit.apply(&mut doc).is_ok(), "{edit:?}");
            let written = doc.to_string();
            assert_ne!(written, text, "{edit:?} changed nothing");
            assert_eq!(written.matches(AGENT_TABLE).count(), 1, "{edit:?}:\n{written}");
            // Read as the dialog reads them (the sample's broken theme
            // keeps a whole load from reading).
            let read: Vec<Profile> = profiles(&doc).unwrap().into_iter().map(|(_, p)| p.unwrap()).collect();
            let agent = read.iter().find(|p| p.name == "Agent").expect("the agent profile");
            assert_eq!(agent.kind(), ProfileKind::Agent, "{edit:?}");
            let names: Vec<&str> = read.iter().map(|p| p.name.as_str()).collect();
            // Shell, Agent, Work: where Agent is after the edit.
            let want_at = match edit {
                ConfigEdit::MoveProfile { at, up } => match (at.index, up) {
                    (0, false) | (1, true) => 0,
                    (1, false) | (2, true) => 2,
                    other => panic!("no such move in the list: {other:?}"),
                },
                ConfigEdit::DeleteProfile { at, .. } => usize::from(at.index > 1),
                ConfigEdit::SetGlobalTheme { .. }
                | ConfigEdit::SaveTheme { .. }
                | ConfigEdit::DeleteTheme { .. }
                | ConfigEdit::SaveRemote { .. }
                | ConfigEdit::DeleteRemote { .. }
                | ConfigEdit::SaveProfile { .. }
                | ConfigEdit::SetFonts(_)
                | ConfigEdit::SetClipboard(_)
                | ConfigEdit::SetGlobalSecret { .. }
                | ConfigEdit::AddRule { .. } => 1,
            };
            assert_eq!(names.iter().position(|n| *n == "Agent"), Some(want_at), "{edit:?}: {names:?}");
        }
        let all = ["AddRule", "DeleteProfile", "DeleteRemote", "DeleteTheme", "MoveProfile", "SaveProfile", "SaveRemote", "SaveTheme", "SetClipboard", "SetFonts", "SetGlobalSecret", "SetGlobalTheme"];
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), all);
    }

    /// xorshift, as the other fuzz tests use.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % n as u64).expect("small")
        }

        fn shuffle<T>(&mut self, items: &mut [T]) {
            for at in (1..items.len()).rev() {
                items.swap(at, self.below(at + 1));
            }
        }
    }

    /// One header of a config with what is below it and the comments that go
    /// with it, and the profile or remote that it is of (`None`: another's).
    struct Part {
        of: Option<String>,
        text: String,
    }

    /// A config whose every part has comments and values that no other has: a
    /// profile's tables in any order below its header, other tables between
    /// them, and a remote's in two places.
    fn random_config(rng: &mut Rng) -> Vec<Part> {
        let mut n = 0;
        let mut part = |of: Option<&str>, header: &str, body: &str| {
            n += 1;
            Part { of: of.map(str::to_owned), text: format!("# above {n}\n{header} # beside {n}\n# within {n}\n{body} # after {n}\n") }
        };
        let mut groups: Vec<Vec<Part>> = Vec::new();
        for p in 0..2 + rng.below(3) {
            let name = format!("p{p}");
            let is_agent = rng.below(4) > 0;
            let kind = if is_agent { "type = \"agent\"\ncommand = \"a\"" } else { "command = \"sh\"" };
            let remote = if rng.below(4) == 0 { "\nremote = \"r0\"" } else { "" };
            let mut tables = vec![part(Some(&name), "[profiles.env]", &format!("A{p} = \"e{p}\""))];
            if is_agent {
                tables.push(part(Some(&name), "[profiles.options]", &format!("mode = \"o{p}\"")));
                for rule in 0..rng.below(4) {
                    tables.push(part(Some(&name), "[[profiles.rules]]", &format!("decision = \"deny\"\nwhen = 'mentions(\"w{p}{rule}\")'")));
                }
            }
            tables.push(part(Some(&name), "[profiles.secrets]", &format!("S{p} = \"s{p}\"")));
            rng.shuffle(&mut tables);
            tables.truncate(rng.below(tables.len() + 1));
            // Another's table among them now and then.
            if rng.below(3) == 0 {
                tables.insert(rng.below(tables.len() + 1), part(None, &format!("[between{p}]"), "x = 1"));
            }
            let mut group = vec![part(Some(&name), "[[profiles]]", &format!("name = \"{name}\"\n{kind}{remote}"))];
            group.append(&mut tables);
            groups.push(group);
        }
        for r in 0..1 + rng.below(2) {
            let name = format!("r{r}");
            let own = part(Some(&name), &format!("[remotes.{name}]"), &format!("type = \"ssh\"\nhost = \"h{r}\""));
            let secrets = part(Some(&name), &format!("[remotes.{name}.secrets]"), &format!("R{r} = \"k{r}\""));
            match rng.below(3) {
                0 => groups.push(vec![own]),
                1 => groups.push(vec![own, secrets]),
                _ => groups.extend([vec![own], vec![secrets]]),
            }
        }
        for (header, body) in [
            ("[themes.t0]", "foreground = \"#ffffff\""),
            ("[font]", "size = 14"),
            ("[[agent.rules]]", "decision = \"ask\"\nwhen = \"true\""),
            ("[[agent.rules]]", "decision = \"deny\"\nwhen = \"false\""),
        ] {
            if rng.below(2) == 0 {
                groups.push(vec![part(None, header, body)]);
            }
        }
        rng.shuffle(&mut groups);
        // The first is written over: the root's own keys.
        std::iter::once(Part { of: None, text: "theme = \"brindle-dark\" # root\ndefault_profile = \"p0\"\n".into() })
            .chain(groups.into_iter().flatten())
            .collect()
    }

    fn entities(text: &str) -> BTreeMap<String, toml::Value> {
        let root: toml::Table = toml::from_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let profiles = root.get("profiles").and_then(toml::Value::as_array).cloned().unwrap_or_default();
        let named = profiles.into_iter().map(|profile| (profile["name"].as_str().expect("a name").to_owned(), profile));
        let remotes = root.get("remotes").and_then(toml::Value::as_table).cloned().unwrap_or_default();
        named.chain(remotes).collect()
    }

    /// Everything of the file but its profiles and remotes, a table's keys each
    /// by itself: `[[agent.rules]]`, the themes, and the root's own keys.
    fn others(text: &str) -> BTreeMap<String, toml::Value> {
        let root: toml::Table = toml::from_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let mut others = BTreeMap::new();
        for (key, value) in root.into_iter().filter(|(key, _)| key != "profiles" && key != "remotes") {
            match value {
                toml::Value::Table(table) => others.extend(table.into_iter().map(|(name, value)| (format!("{key}.{name}"), value))),
                value => _ = others.insert(key, value),
            }
        }
        others
    }

    /// The security review's B1: whatever an edit adds, moves, renames, or
    /// deletes, every other profile and remote, and the rest of the file, keeps
    /// its values, its rules, and its comments exactly as they were. A table that ends up below another's
    /// header is another's.
    #[test]
    fn an_edit_leaves_every_other_profile_and_remote_as_it_was() {
        for seed in 1..=3000_u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let parts = random_config(&mut rng);
            let mut text = parts.iter().map(|part| part.text.as_str()).collect::<Vec<_>>().join("\n");
            // A comment at the end is below the last table: a rule that was
            // commented out, say.
            let end = format!("{}\n# the end\n", parts.last().expect("some").text);
            text.push_str("\n# the end\n");
            let mut gone: Vec<String> = Vec::new();
            for step in 0..1 + rng.below(3) {
                let before = entities(&text);
                let doc = parse(&text).unwrap();
                let listed = profiles(&doc).unwrap();
                let index = rng.below(listed.len());
                let name = listed[index].0.clone().expect("a name");
                let opened = listed[index].1.clone().expect("it is read");
                let at = ProfileRef { index, name: Some(name.clone()) };
                let new = format!("new{step}");
                let env = BTreeMap::from([("N".to_owned(), "1".to_owned())]);
                let fresh = Profile { name: new.clone(), env: env.clone(), ..Profile::default() };
                let r0 = named_remotes(&doc).unwrap().into_iter().next();
                // What the edit is of, by its name before and after.
                let (edit, edited, now): (ConfigEdit, Option<String>, Option<String>) = match rng.below(17) {
                    0 => (ConfigEdit::SaveProfile { at: None, opened: None, profile: fresh, default: DefaultChange::Keep }, None, Some(new)),
                    1 => {
                        let default = DefaultChange::Set(new.clone());
                        let profile = Profile { env: BTreeMap::new(), ..fresh };
                        (ConfigEdit::SaveProfile { at: None, opened: None, profile, default }, None, Some(new))
                    }
                    2 => {
                        let profile = Profile { font_size: Some(17.0), ..opened.clone() };
                        (ConfigEdit::SaveProfile { at: Some(at), opened: Some(opened), profile, default: DefaultChange::Keep }, Some(name.clone()), Some(name))
                    }
                    3 => {
                        let default = DefaultChange::Rename { old: name.clone(), new: new.clone() };
                        let profile = Profile { name: new.clone(), env, options: BTreeMap::new(), ..opened.clone() };
                        (ConfigEdit::SaveProfile { at: Some(at), opened: Some(opened), profile, default }, Some(name), Some(new))
                    }
                    4 | 5 => (ConfigEdit::MoveProfile { at, up: rng.below(2) == 0 }, None, None),
                    6 => (ConfigEdit::DeleteProfile { at, name: name.clone() }, Some(name), None),
                    7 => (ConfigEdit::SetGlobalTheme { name: "x".into() }, None, None),
                    8 => {
                        let theme = builtin_theme("brindle-dark").expect("a theme");
                        (ConfigEdit::SaveTheme { original: None, name: new, theme }, None, None)
                    }
                    9 => (ConfigEdit::SetFonts(vec![FontChange::Size(17.0), FontChange::UiFamily(Some("X".into()))]), None, None),
                    10 => (ConfigEdit::SetClipboard(vec![ClipboardChange::CopyOnSelect(true)]), None, None),
                    11 => (ConfigEdit::SetGlobalSecret { name: "K".into(), on: true }, None, None),
                    12 => {
                        let Some((old, Ok(remote))) = r0 else { continue };
                        let remote = Remote { cwd: Some("/srv".into()), ..remote };
                        let (original, name) = if rng.below(2) == 0 { (None, new.clone()) } else { (Some(old.clone()), new.clone()) };
                        (ConfigEdit::SaveRemote { original: original.clone(), name, remote }, original, Some(new))
                    }
                    13 => (ConfigEdit::AddRule { list: RulesOf::EveryAgent, rule: allow("true") }, None, None),
                    14 | 15 => (ConfigEdit::AddRule { list: RulesOf::Profile(at), rule: allow("true") }, None, None),
                    _ => {
                        let Some((old, _)) = r0 else { continue };
                        (ConfigEdit::DeleteRemote { name: old.clone() }, Some(old), None)
                    }
                };
                let mut doc = doc;
                if edit.apply(&mut doc).is_err() {
                    // The last profile, or a remote in use: nothing is written.
                    continue;
                }
                let after = doc.to_string();
                let found = entities(&after);
                let said = || format!("seed {seed}, step {step}: {edit:?}\n---- before\n{text}\n---- after\n{after}");
                let renamed_remote = match &edit {
                    ConfigEdit::SaveRemote { original: Some(old), name, .. } => Some((old.clone(), name.clone())),
                    _ => None,
                };
                for (name, value) in &before {
                    if edited.as_ref() == Some(name) {
                        // Its rules are no field of the editor's.
                        let kept = now.as_ref().map(|now| &found[now]);
                        assert!(kept.is_none_or(|kept| kept.get("rules") == value.get("rules")), "{name}'s rules: {}", said());
                        gone.push(name.clone());
                        continue;
                    }
                    let mut value = value.clone();
                    if let (Some((old, new)), Some(remote)) = (&renamed_remote, value.get_mut("remote"))
                        && remote.as_str() == Some(old)
                    {
                        *remote = toml::Value::from(new.as_str());
                        // Its header's part changed with it.
                        gone.push(name.clone());
                    }
                    if let ConfigEdit::AddRule { list: RulesOf::Profile(at), rule } = &edit
                        && at.name.as_ref() == Some(name)
                    {
                        with_rule(&mut value, rule);
                    }
                    assert_eq!(found.get(name), Some(&value), "{name}: {}", said());
                }
                // And the rest of the file, but for the keys that the edit is of.
                let is_of = |key: &str| match &edit {
                    ConfigEdit::SetGlobalTheme { .. } => key == "theme",
                    ConfigEdit::SaveTheme { name, .. } => key == format!("themes.{name}"),
                    ConfigEdit::SetFonts(_) => key == "font.size" || key == "ui_font.family",
                    ConfigEdit::SetClipboard(_) => key.starts_with("clipboard") || key == "copy_on_select",
                    ConfigEdit::SetGlobalSecret { .. } => key == "global_secrets",
                    ConfigEdit::SaveProfile { .. } | ConfigEdit::DeleteProfile { .. } => key == "default_profile",
                    // The list itself was read again by the edit.
                    ConfigEdit::AddRule { list: RulesOf::EveryAgent, .. } => key == "agent.rules",
                    _ => false,
                };
                let (was, is) = (others(&text), others(&after));
                for key in was.keys().chain(is.keys()).filter(|key| !is_of(key)) {
                    assert_eq!(was.get(key), is.get(key), "{key}: {}", said());
                }
                if matches!(edit, ConfigEdit::SetFonts(_)) {
                    gone.push("[font]".to_owned());
                }
                let extra: Vec<&String> = found.keys().filter(|name| !before.contains_key(*name) && now.as_ref() != Some(*name)).collect();
                assert!(extra.is_empty(), "{extra:?}: {}", said());
                if let (None, Some(now)) = (&edited, &now) {
                    assert!(found[now].get("rules").is_none(), "the new one's rules: {}", said());
                }
                if step == 0 && matches!(edit, ConfigEdit::SaveProfile { at: None, .. } | ConfigEdit::SaveRemote { original: None, .. } | ConfigEdit::SaveTheme { .. }) {
                    assert!(after.contains(&end), "the comment at the end: {}", said());
                }
                for part in &parts {
                    // The root's own keys are compared above.
                    let is_gone = |of: &String| part.of.as_ref().map_or(part.text.contains(&format!("\n{of} ")), |own| own == of);
                    let is_kept = part.text.starts_with("# above") && !gone.iter().any(is_gone);
                    assert!(!is_kept || after.contains(&part.text), "{:?} isn't as it was: {}", part.text, said());
                }
                text = after;
            }
        }
    }

    /// An `allow` rule with no name.
    fn allow(when: &str) -> NewRule {
        NewRule { name: None, decision: RuleDecision::Allow, when: when.into() }
    }

    /// Adds `rule` to the profile `value`, as it is read.
    fn with_rule(value: &mut toml::Value, rule: &NewRule) {
        let table = value.as_table_mut().expect("a profile");
        let rules = table.entry("rules").or_insert(toml::Value::Array(Vec::new())).as_array_mut().expect("a list");
        rules.push(toml::Value::Table(toml::toml! { decision = "allow" }));
        let new = rules.last_mut().and_then(toml::Value::as_table_mut).expect("the new one");
        new.insert("when".into(), rule.when.as_str().into());
    }

    /// `text` with the rule added.
    fn added(text: &str, list: RulesOf, rule: NewRule) -> Result<String, String> {
        edited(Some(text), |doc| ConfigEdit::AddRule { list, rule }.apply(doc)).map(|(text, _)| text)
    }

    fn of_profile(index: usize, name: &str) -> RulesOf {
        RulesOf::Profile(ProfileRef { index, name: Some(name.into()) })
    }

    /// Each filter of the list of `profile`, or of every agent's, as a load
    /// reads them; the list must have no error.
    fn filters(text: &str, profile: Option<&str>) -> Vec<String> {
        let config = crate::config::Config::parse(text).unwrap_or_else(|e| panic!("{e:?}\n{text}")).config;
        let list = profile.map_or(&config.agent.rules, |name| &config.profile(name).expect("the profile").rules);
        assert!(list.faults().is_empty(), "{text}");
        list.form().rules().iter().map(|rule| rule.when.clone()).collect()
    }

    /// `agents-permission-rules` 7.2: a first rule and a later one in each
    /// list, below the profile that they are of, with every other byte kept.
    #[test]
    fn a_rule_is_added_last_in_its_list() {
        const TEXT: &str = "\
# mine
[agent] # agents
plan_details = \"open\"

[[profiles]]
name = \"One\" # the first
type = \"agent\"
command = \"a\"

[profiles.env]
A = \"1\"

# the second
[[profiles]]
name = \"Two\"
type = \"agent\"
command = \"b\"

[font]
size = 14
# the end
";
        const HEAD: &str = "[[profiles]]\nname = \"Two\"";
        let one = added(TEXT, of_profile(0, "One"), NewRule { name: Some("tests".into()), ..allow("runs(\"cargo test\")") }).unwrap();
        let table = "\n[[profiles.rules]]\nname = \"tests\"\ndecision = \"allow\"\nwhen = 'runs(\"cargo test\")'\n";
        assert_eq!(one, TEXT.replace("A = \"1\"\n", &format!("A = \"1\"\n{table}")));
        let two = added(&one, of_profile(0, "One"), NewRule { decision: RuleDecision::Deny, ..allow("false") }).unwrap();
        let second = "\n[[profiles.rules]]\ndecision = \"deny\"\nwhen = 'false'\n";
        assert_eq!(two, one.replace(table, &format!("{table}{second}")));
        assert_eq!(filters(&two, Some("One")), ["runs(\"cargo test\")", "false"]);
        assert!(filters(&two, Some("Two")).is_empty() && two.contains(HEAD), "{two}");
        let other = added(&two, of_profile(1, "Two"), allow("true")).unwrap();
        assert_eq!((filters(&other, Some("One")).len(), filters(&other, Some("Two"))), (2, vec!["true".to_owned()]));

        let first = added(TEXT, RulesOf::EveryAgent, allow("true")).unwrap();
        let table = "\n[[agent.rules]]\ndecision = \"allow\"\nwhen = 'true'\n";
        assert_eq!(first, TEXT.replace("\"open\"\n", &format!("\"open\"\n{table}")));
        let later = added(&first, RulesOf::EveryAgent, NewRule { decision: RuleDecision::Ask, ..allow("false") }).unwrap();
        assert_eq!(later, first.replace(table, &format!("{table}{}", table.replace("allow", "ask").replace("true", "false"))));
        assert_eq!(filters(&later, None), ["true", "false"]);
    }

    /// The first rule of a file that has no `[agent]`, of no file, and of one
    /// whose last comment is below the list.
    #[test]
    fn a_first_rule_goes_where_there_is_no_agent_table() {
        assert_eq!(added("", RulesOf::EveryAgent, allow("true")).unwrap().trim_start(), "[[agent.rules]]\ndecision = \"allow\"\nwhen = 'true'\n");
        let dotted = added("agent.plan_details = \"open\"\n\n[font]\nsize = 14\n", RulesOf::EveryAgent, allow("true"));
        // Whether TOML has it or not, nothing that a load can't read is written.
        assert!(dotted.as_ref().map_or(true, |text| filters(text, None) == ["true"]), "{dotted:?}");
        let (text, _) = edited(None, |doc| ConfigEdit::AddRule { list: RulesOf::EveryAgent, rule: allow("true") }.apply(doc)).unwrap();
        assert_eq!(filters(&text, None), ["true"]);
        assert_eq!(text.replacen("\n[[agent.rules]]\ndecision = \"allow\"\nwhen = 'true'\n", "", 1), DEFAULT_CONFIG);
        let end = "[agent]\n\n[[agent.rules]]\ndecision = \"deny\"\nwhen = 'false'\n\n# [[agent.rules]]\n# when = 'off'\n";
        let text = added(end, RulesOf::EveryAgent, allow("true")).unwrap();
        assert!(text.starts_with(end), "{text}");
        assert_eq!(filters(&text, None), ["false", "true"]);
    }

    /// The profile that a config with none has is a terminal's: a rule for
    /// every agent leaves it unwritten, and it takes none, as no terminal's
    /// profile does.
    #[test]
    fn a_terminals_profile_and_the_implicit_one_take_no_rule() {
        let text = added("[font]\nsize = 14\n", RulesOf::EveryAgent, allow("true")).unwrap();
        assert!(!text.contains("profiles"), "{text}");
        assert_eq!(crate::config::Config::parse(&text).unwrap().config.profiles[0].name, IMPLICIT_PROFILE);
        for text in ["[font]\nsize = 14\n", "[[profiles]]\nname = \"Shell\"\n", "[[profiles]]\nname = \"Shell\"\ntype = \"terminal\"\n"] {
            let mut doc = parse(text).unwrap();
            assert_eq!(add_rule(&mut doc, &of_profile(0, IMPLICIT_PROFILE), &allow("true")), Err(NOT_AN_AGENT.into()));
            assert_eq!(doc.to_string(), text);
        }
        let agent = "[[profiles]]\nname = \"One\"\ntype = \"agent\"\ncommand = \"a\"\n";
        assert_eq!(added(agent, of_profile(0, "Two"), allow("true")), Err(PROFILES_CHANGED.into()));
        assert_eq!(added(agent, of_profile(1, "One"), allow("true")), Err(PROFILES_CHANGED.into()));
        // Nobody could say whose the rule is, so it would break both.
        let why = added(&format!("{agent}\n{}", agent.replace("One", "one")), of_profile(0, "One"), allow("true")).unwrap_err();
        assert!(why.starts_with("2 agent profiles are named \"One\""), "{why}");
    }

    /// Lists and tables that are written inline stay so, with their comments.
    #[test]
    fn a_rule_is_added_to_an_inline_list() {
        let profiles = "profiles = [\n  { name = \"One\", type = \"agent\", command = \"a\" }, # one\n  { name = \"Two\", type = \"agent\", command = \"b\" },\n]\n";
        let text = added(profiles, of_profile(0, "One"), allow("runs(\"ls\")")).unwrap();
        let rule = |when: &str| format!("{{ decision = \"allow\", when = '{when}' }}");
        // The space that was before the brace stays where it was.
        assert_eq!(text, profiles.replace("command = \"a\" }", &format!("command = \"a\" , rules = [{}] }}", rule("runs(\"ls\")"))));
        let text = added(&text, of_profile(0, "One"), allow("false")).unwrap();
        assert_eq!((filters(&text, Some("One")), filters(&text, Some("Two")).len()), (vec!["runs(\"ls\")".to_owned(), "false".to_owned()], 0));
        assert!(text.contains("# one"), "{text}");

        let inline = "agent = { plan_details = \"open\" } # agents\n";
        let text = added(inline, RulesOf::EveryAgent, allow("true")).unwrap();
        assert!(filters(&text, None) == ["true"] && text.contains("# agents"), "{text}");

        let lines = "[agent]\nrules = [\n    # no rm\n    { decision = \"deny\", when = 'mentions(\"rm\")' }, # never\n]\n";
        let text = added(lines, RulesOf::EveryAgent, allow("true")).unwrap();
        assert_eq!(text, lines.replace("# never\n", &format!("# never\n    {},\n", rule("true"))));
        let empty = added("[agent]\nrules = [] # none yet\n", RulesOf::EveryAgent, allow("true")).unwrap();
        assert_eq!(empty, format!("[agent]\nrules = [{}] # none yet\n", rule("true")));
    }

    /// A filter is read back as it was typed, whatever quotes it has, and is
    /// written in single ones where they can hold it.
    #[test]
    fn a_filter_keeps_its_quotes() {
        for (when, written) in [
            (r#"runs("cargo test")"#, r#"when = 'runs("cargo test")'"#),
            (r#"mentions("it's")"#, r#"when = "mentions(\"it's\")""#),
            (r#"mentions("a\\b")"#, r#"when = 'mentions("a\\b")'"#),
            (r#"mentions("'''\\\"\"")"#, r#"when = "mentions(\"'''\\\\\\\"\\\"\")""#),
            ("true and\n\ttrue", r#"when = "true and\n\ttrue""#),
        ] {
            for before in ["", "agent = { rules = [] }\n"] {
                let text = added(before, RulesOf::EveryAgent, allow(when)).unwrap_or_else(|e| panic!("{when}: {e}"));
                assert_eq!(filters(&text, None), [when]);
                assert!(text.contains(written), "{written}: {text}");
            }
        }
        let named = added("", RulesOf::EveryAgent, NewRule { name: Some("it's \"mine\"".into()), ..allow("true") }).unwrap();
        assert!(named.contains(r#"name = "it's \"mine\"""#), "{named}");
    }

    /// A list that is full, or that would be too long, and a rule that can't be
    /// used: refused with the reason, and the document stays as it was.
    #[test]
    fn a_full_list_and_a_rule_that_cannot_be_used_are_refused() {
        let rules = |count: usize, when: &str| format!("[[agent.rules]]\ndecision = \"deny\"\nwhen = '{when}'\n\n").repeat(count);
        let refused = |text: &str, rule: NewRule, why: &str| {
            let mut doc = parse(text).unwrap();
            let said = add_rule(&mut doc, &RulesOf::EveryAgent, &rule).unwrap_err();
            assert!(said.starts_with("The rule can't be added: ") && said.contains(why), "{said}");
            assert_eq!(doc.to_string(), text);
        };
        assert_eq!(filters(&added(&rules(255, "false"), RulesOf::EveryAgent, allow("true")).unwrap(), None).len(), 256);
        refused(&rules(256, "false"), allow("true"), "at most 256 rules");
        let long = format!("mentions(\"{}\")", "a".repeat(4000));
        refused(&rules(16, &long), allow(&long), "at most 64 KiB");
        refused("", allow("range(1e12)"), "range");
        refused("", allow(""), "");
        refused("", NewRule { name: Some("a\nb".into()), ..allow("true") }, "a name has");
    }

    /// Nothing is added to a list with an error, which is named, whichever way
    /// it is broken; an error in another list, or elsewhere in the file, is no
    /// matter.
    #[test]
    fn a_broken_list_takes_no_rule() {
        let good = "[[agent.rules]]\ndecision = \"deny\"\nwhen = 'false'\n\n";
        for (text, which) in [
            (format!("{good}[[agent.rules]]\nname = \"bad\"\ndecision = \"allow\"\nwhen = 'nope('\n"), "Fix rule 2 \"bad\" first: "),
            (format!("{good}[[agent.rules]]\nwhen = 'true'\n"), "Fix rule 2 first: it has no `decision`"),
            ("[agent]\nrules = \"all\"\n".to_owned(), "Fix the list first: `rules` is a list"),
            ("[agent.rules]\ndecision = \"deny\"\n".to_owned(), "Fix the list first: `rules` is a list"),
        ] {
            let why = added(&text, RulesOf::EveryAgent, allow("true")).unwrap_err();
            assert!(why.contains(which), "{which}: {why}");
        }
        let elsewhere = format!("theme = 7\n\n{good}[[profiles]]\nname = \"One\"\ntype = \"agent\"\ncommand = \"a\"\n\n[[profiles.rules]]\nwhen = 'true'\n");
        assert!(added(&elsewhere, RulesOf::EveryAgent, allow("true")).is_ok());
        assert!(added(&elsewhere, of_profile(0, "One"), allow("true")).is_err());
        // `agent` that is no table at all.
        assert!(added("agent = 7\n", RulesOf::EveryAgent, allow("true")).is_err());
    }

    /// A file that isn't TOML is refused as for every other edit.
    #[test]
    fn no_rule_is_added_to_a_file_that_is_not_toml() {
        let why = added("[agent\n", RulesOf::EveryAgent, allow("true")).unwrap_err();
        assert!(why.starts_with("the config file is not valid TOML; fix it first."), "{why}");
    }

    #[test]
    fn file_text_reads_a_missing_file_as_none() {
        let path = Path::new("/c/config.toml");
        assert_eq!(text_from(path, Ok("x".into())), Ok(Some("x".to_string())));
        assert_eq!(text_from(path, Err(std::io::Error::from(std::io::ErrorKind::NotFound))), Ok(None));
        let denied = text_from(path, Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))).unwrap_err();
        assert!(denied.starts_with("reading /c/config.toml: "), "{denied}");
    }
}
