//! What the rule editor holds and says (OpenSpec change
//! `agents-permission-rules`, design decision 11): the filter and the name as
//! typed, the server's suggestions and its answers to the filter, and from them
//! the one status line, what Save does, and when to ask the server again.
//!
//! Brindle reads and warns of a filter itself (`brindle-rules`). Only the
//! server has the request whole, so only it suggests and says whether a filter
//! matches. One try is on its way at a time, and an answer counts for the
//! filter it was asked for.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_remote_protocol::client::{RULE_TRY_REPLACED, RuleAllows, RuleSuggestion, RuleTried};
use brindle_rules::{Decision, Filter, NAME, is_name, lint};

use crate::agent::asked;

pub const CHOOSE: &str = "Choose what to allow, or write a rule.";
pub const MATCHES: &str = "Matches this request.";
pub const DOESNT_MATCH: &str = "Doesn't match this request.";
pub const CHECKING: &str = "Checking this request\u{2026}";
pub const NOT_WAITING: &str = "This request no longer waits, so the rule can't be checked against it.";
pub const NOT_KEPT: &str = "This request can't be read again, so the rule can't be checked against it.";

/// The most characters of an agent's text in a suggestion's label.
const SHOWN: usize = 80;

/// The list a rule is saved in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveIn {
    /// The zone's profile's.
    Profile,
    EveryAgent,
}

/// What the dialog has under `Allow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offers {
    /// The labels of the suggestions, the narrowest first.
    Some(Vec<String>),
    /// Why there are none.
    None(&'static str),
}

/// The line under the filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Said plainly.
    Line(String),
    /// The filter is invalid, for this reason.
    Error(String),
}

/// What the server said of the filter it was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// Whether it matches the request.
    Matches(bool),
    /// It can't use the filter, and why.
    Refused(String),
    /// No answer came, and why.
    Nothing(String),
    /// An answer to a try with no filter.
    Suggestions,
}

/// Whether the request is there to try a rule on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Waits,
    /// It waits for no answer any more.
    Gone,
    /// The server doesn't have it to read again.
    Lost,
}

pub struct Model {
    filter: String,
    /// The name of a rule that is about the request: its subject, or its
    /// command as rules see it once the server has said that it differs.
    opening: String,
    /// The name as the person left it, once they changed it.
    typed: Option<String>,
    save_in: SaveIn,
    suggestions: Vec<RuleSuggestion>,
    /// Whether the server has said which suggestions there are.
    suggested: bool,
    /// The suggestion whose text the filter is, while it still is.
    chosen: Option<usize>,
    request: Request,
    /// The try on its way, by its filter.
    asked: Option<Option<String>>,
    /// The filter of the newest answer, and the answer.
    answer: Option<(Option<String>, Said)>,
    /// Why the rule wasn't saved.
    failed: Option<String>,
}

impl Model {
    /// Opened on a request about `subject`, its command or its file, which
    /// the name starts as.
    pub fn new(subject: Option<&str>) -> Self {
        Self {
            filter: String::new(),
            opening: subject.map(opening_name).unwrap_or_default(),
            typed: None,
            save_in: SaveIn::Profile,
            suggestions: Vec::new(),
            suggested: false,
            chosen: None,
            request: Request::Waits,
            asked: None,
            answer: None,
            failed: None,
        }
    }

    #[cfg(test)]
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// The rule's name: the one that was typed, else the request's subject
    /// while the filter is empty or a chosen suggestion. A filter written by
    /// hand may allow far more than this request, so its subject would
    /// mislead, and such a rule goes by its number.
    pub fn name(&self) -> &str {
        match &self.typed {
            Some(typed) => typed,
            None if self.chosen.is_some() || self.filter.trim().is_empty() => &self.opening,
            None => "",
        }
    }

    pub fn save_in(&self) -> SaveIn {
        self.save_in
    }

    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    /// The filter as it was typed.
    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        self.filter = filter.to_owned();
        self.chosen = None;
        self.failed = None;
    }

    /// The person typed `name`, which stays from then on, empty too.
    pub fn set_name(&mut self, name: &str) {
        if self.name() == name {
            return;
        }
        self.typed = Some(name.to_owned());
        self.failed = None;
    }

    pub fn set_save_in(&mut self, save_in: SaveIn) {
        self.save_in = save_in;
        self.failed = None;
    }

    /// Suggestion `index` is chosen: its text becomes the filter, which is
    /// returned.
    pub fn choose(&mut self, index: usize) -> Option<String> {
        let filter = self.suggestions.get(index)?.filter.clone();
        self.set_filter(&filter);
        self.chosen = Some(index);
        Some(filter)
    }

    /// The request no longer waits, as the zone's conversation says.
    pub fn request_answered(&mut self) {
        self.request = Request::Gone;
    }

    /// Whether the request waits, so that saving answers it too.
    pub fn answers(&self) -> bool {
        self.request != Request::Gone
    }

    /// The filter, when it holds one that can be read.
    fn readable(&self) -> Option<&str> {
        let filter = self.filter.as_str();
        (!filter.trim().is_empty() && Filter::read(filter).is_ok()).then_some(filter)
    }

    /// The filter of the try to send now, if one is due: none while one is on
    /// its way, once the request is gone, or for what was answered already.
    /// The first asks for the suggestions, with no filter.
    pub fn next_try(&mut self) -> Option<Option<String>> {
        if self.asked.is_some() || self.request != Request::Waits {
            return None;
        }
        let when = self.readable().map(str::to_owned);
        let answered = self.answer.as_ref().is_some_and(|(of, _)| *of == when);
        if answered || (when.is_none() && self.suggested) {
            return None;
        }
        self.asked = Some(when.clone());
        Some(when)
    }

    /// The server's answer to the try on its way.
    pub fn tried(&mut self, tried: RuleTried) {
        let Some(when) = self.asked.take() else { return };
        match tried.known() {
            RuleTried::Waits { suggestions, would_allow, command } => {
                // Rules see the command without the agent's wrapper, and the
                // server says so only where it isn't what the log has.
                if let Some(command) = command {
                    self.opening = opening_name(&command);
                }
                self.suggestions = suggestions;
                self.suggested = true;
                let said = would_allow.map_or(Said::Suggestions, Said::Matches);
                self.answer = Some((when, said));
            }
            RuleTried::Gone => self.request = Request::Gone,
            RuleTried::Lost => self.request = Request::Lost,
            RuleTried::Refused { why } => self.answer = Some((when, Said::Refused(why))),
        }
    }

    /// The try on its way got no answer, for `why`: one that a newer try
    /// replaced is due again, and any other isn't asked again for the same
    /// filter.
    pub fn not_tried(&mut self, why: &str) {
        let Some(when) = self.asked.take() else { return };
        if !why.ends_with(RULE_TRY_REPLACED) {
            self.answer = Some((when, Said::Nothing(why.to_owned())));
        }
    }

    pub fn offers(&self) -> Offers {
        if !self.suggestions.is_empty() {
            return Offers::Some(self.suggestions.iter().map(label).collect());
        }
        Offers::None(match self.request {
            Request::Gone => "The request no longer waits, so there are no suggestions.",
            Request::Lost => "The request can't be read again, so there are no suggestions.",
            Request::Waits if self.suggested => "Brindle has no rule to suggest for this request.",
            Request::Waits if self.answer.is_some() => "The server can't be asked, so there are no suggestions.",
            Request::Waits => "Reading the request\u{2026}",
        })
    }

    pub fn status(&self) -> Status {
        if self.filter.trim().is_empty() {
            return Status::Line(CHOOSE.to_owned());
        }
        if let Err(refusal) = Filter::read(&self.filter) {
            return Status::Error(sentence(&refusal.to_string()));
        }
        let answer = self.answer.as_ref().filter(|(of, _)| of.as_deref() == Some(self.filter.as_str()));
        if let Some((_, Said::Refused(why))) = answer {
            return Status::Error(sentence(&format!("the server can't read this: {why}")));
        }
        Status::Line(match (self.request, answer) {
            (Request::Gone, _) => NOT_WAITING.to_owned(),
            (Request::Lost, _) => NOT_KEPT.to_owned(),
            (Request::Waits, Some((_, Said::Matches(true)))) => MATCHES.to_owned(),
            (Request::Waits, Some((_, Said::Matches(false)))) => DOESNT_MATCH.to_owned(),
            (Request::Waits, Some((_, Said::Nothing(why)))) => sentence(&format!("couldn't check against this request: {why}")),
            (Request::Waits, Some((_, Said::Suggestions | Said::Refused(_))) | None) => CHECKING.to_owned(),
        })
    }

    /// What to warn of in the filter. A warning stops nothing.
    pub fn warnings(&self) -> Vec<String> {
        let Some(filter) = self.readable().and_then(|filter| Filter::read(filter).ok()) else { return Vec::new() };
        lint(Decision::Allow, &filter).into_iter().map(|warning| sentence(&warning.to_string())).collect()
    }

    /// Whether the filter can be saved: it can be read, here and, as far as is
    /// known, on the server.
    pub fn can_save(&self) -> bool {
        let refused = self.answer.as_ref().is_some_and(|(of, said)| of.as_deref() == Some(self.filter.as_str()) && matches!(said, Said::Refused(_)));
        self.readable().is_some() && !refused
    }

    pub fn save_label(&self) -> &'static str {
        match self.answers() {
            true => "Save and Allow Once",
            false => "Save",
        }
    }

    /// The rule to save: its name, none when nothing is typed, and its filter.
    pub fn rule(&self) -> Option<(Option<String>, String)> {
        let name = Some(self.name().trim()).filter(|name| !name.is_empty()).map(str::to_owned);
        self.can_save().then(|| (name, self.filter.clone()))
    }

    pub fn save_failed(&mut self, why: String) {
        self.failed = Some(why);
    }

    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The dump's `--- rule editor` lines.
    pub fn describe(&self) -> String {
        let offers = match self.offers() {
            Offers::Some(labels) => labels.iter().enumerate().map(|(ix, label)| format!("--- rule editor offer {ix} {label:?}\n")).collect(),
            Offers::None(why) => format!("--- rule editor offers none {why:?}\n"),
        };
        let status = match self.status() {
            Status::Line(text) => format!("status={text:?}"),
            Status::Error(text) => format!("error={text:?}"),
        };
        let chosen = self.chosen.map_or("none".to_owned(), |ix| ix.to_string());
        let save = match self.can_save() {
            true => "on",
            false => "off",
        };
        let failed = self.failed.as_ref().map(|why| format!("--- rule editor failed {why:?}\n")).unwrap_or_default();
        format!(
            "{offers}--- rule editor filter={:?} name={:?} chosen={chosen} save={save} button={:?} {status}\n{failed}",
            self.filter,
            self.name(),
            self.save_label()
        )
    }
}

/// The name a rule starts with: `subject` as a request's row writes it, on
/// one line, cut to what a name may have; none when that still isn't a name.
fn opening_name(subject: &str) -> String {
    let name = asked::on_one_line(subject, NAME).replace('\t', " ");
    let name = name.trim();
    match is_name(name) {
        true => name.to_owned(),
        false => String::new(),
    }
}

/// `text` as a sentence of the dialog's: a capital first, and a full stop.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut sentence: String = chars.next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
    sentence.push_str(chars.as_str());
    if !sentence.ends_with(['.', '!', '?', '\u{2026}']) {
        sentence.push('.');
    }
    sentence
}

/// An agent's text as a label shows it: on one line, with what can't be seen
/// written out, and cut.
fn clean(text: &str) -> String {
    let shown = asked::written_out(text).replace('\n', " ");
    match shown.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}\u{2026}", &shown[..end]),
        None => shown,
    }
}

/// What a suggestion allows, in Brindle's words (decision 11).
fn label(suggestion: &RuleSuggestion) -> String {
    // Several files are offered as one filter that names each.
    let several = suggestion.filter.contains("\" or . == \"");
    let file = if several { "these files" } else { "this file" };
    match &suggestion.allows {
        RuleAllows::ThisCommand => "This exact command, in this directory".to_owned(),
        RuleAllows::AnyArguments { words } => format!("{}, with any arguments, in the session's directory", clean(words)),
        RuleAllows::ShortArguments { words } => {
            format!("{}, with any arguments but long options and paths, in the session's directory", clean(words))
        }
        RuleAllows::Parts { each } => {
            let named = |short: bool| {
                let words: Vec<String> = each.iter().filter(|command| command.short == short).map(|command| clean(&command.words)).collect();
                match words.as_slice() {
                    [] => None,
                    [one] => Some(one.clone()),
                    [one, two] => Some(format!("{one} and {two}")),
                    [first @ .., last] => Some(format!("{}, and {last}", first.join(", "))),
                }
            };
            match (named(true), named(false)) {
                (Some(short), Some(any)) => {
                    format!("{any}, with any arguments, and {short}, with any but long options and paths, in the session's directory")
                }
                (Some(short), None) => format!("{short}, with any arguments but long options and paths, in the session's directory"),
                (None, any) => format!("{}, with any arguments, in the session's directory", any.unwrap_or_default()),
            }
        }
        RuleAllows::ChangeFiles => format!("Any change to {file}"),
        RuleAllows::ReadFiles => format!("Reading {file}"),
        RuleAllows::ChangeDirectory => "Any change in the session's directory".to_owned(),
        RuleAllows::ReadDirectory => "Reading in the session's directory".to_owned(),
        RuleAllows::ThisTool { server, tool } => format!("{} of {}, with any arguments", clean(tool), clean(server)),
        RuleAllows::ThisUrl => "This exact URL".to_owned(),
        // Left out as the answer is read (`RuleTried::known`).
        RuleAllows::Unknown { .. } => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::AllowedCommand;

    use super::*;

    fn suggestion(allows: RuleAllows, filter: &str) -> RuleSuggestion {
        RuleSuggestion { allows, filter: filter.to_owned() }
    }

    fn waits(would_allow: Option<bool>) -> RuleTried {
        let suggestions = vec![
            suggestion(RuleAllows::ThisCommand, ".command == \"ls\""),
            suggestion(RuleAllows::Unknown { kind: "later".into() }, "true"),
            suggestion(RuleAllows::AnyArguments { words: "ls".into() }, "runs(\"ls\")"),
        ];
        RuleTried::Waits { suggestions, would_allow, command: None }
    }

    /// Opened, and with the server's suggestions.
    fn opened() -> Model {
        let mut model = Model::new(None);
        assert_eq!(model.next_try(), Some(None), "the suggestions");
        model.tried(waits(None));
        model
    }

    fn line(model: &Model) -> String {
        match model.status() {
            Status::Line(text) => text,
            Status::Error(text) => panic!("{text}"),
        }
    }

    fn error(model: &Model) -> String {
        match model.status() {
            Status::Error(text) => text,
            Status::Line(text) => panic!("{text}"),
        }
    }

    #[test]
    fn it_opens_with_nothing_chosen_and_saving_off() {
        let mut model = Model::new(None);
        assert_eq!((model.offers(), line(&model).as_str(), model.can_save()), (Offers::None("Reading the request\u{2026}"), CHOOSE, false));
        model = opened();
        let labels = ["This exact command, in this directory", "ls, with any arguments, in the session's directory"];
        assert_eq!(model.offers(), Offers::Some(labels.map(str::to_owned).to_vec()), "the unknown one is left out");
        assert_eq!(model.next_try(), None);
        assert_eq!((model.chosen(), model.filter(), model.rule()), (None, "", None));
        assert_eq!(model.save_label(), "Save and Allow Once");
    }

    #[test]
    fn a_suggestion_is_marked_only_until_its_text_changes() {
        let mut model = opened();
        assert_eq!(model.choose(1).as_deref(), Some("runs(\"ls\")"));
        assert_eq!((model.chosen(), model.can_save()), (Some(1), true));
        // What the text area says back of the text it was given.
        model.set_filter("runs(\"ls\")");
        assert_eq!(model.chosen(), Some(1));
        model.set_filter("runs(\"l\")");
        model.set_filter("runs(\"ls\")");
        assert_eq!((model.chosen(), model.can_save()), (None, true));
        model.set_filter("");
        assert_eq!((model.chosen(), model.can_save(), line(&model).as_str()), (None, false, CHOOSE));
        assert_eq!(model.choose(7), None);
    }

    #[test]
    fn a_filter_typed_without_a_choice_is_tried_and_can_be_saved() {
        let mut model = opened();
        model.set_filter(".kind == \"execute\"");
        assert_eq!((model.chosen(), model.can_save(), line(&model).as_str()), (None, true, CHECKING));
        assert_eq!(model.next_try(), Some(Some(".kind == \"execute\"".into())));
        model.tried(waits(Some(true)));
        assert_eq!(line(&model), MATCHES);
        model.set_filter("runs(\"cargo build\")");
        assert_eq!(line(&model), CHECKING, "the answer was for another filter");
        assert_eq!(model.next_try(), Some(Some("runs(\"cargo build\")".into())));
        model.tried(waits(Some(false)));
        assert_eq!(line(&model), DOESNT_MATCH);
    }

    #[test]
    fn one_try_is_on_its_way_and_a_late_answer_counts_for_its_own_filter() {
        let mut model = opened();
        model.set_filter("true");
        assert_eq!(model.next_try(), Some(Some("true".into())));
        model.set_filter("false");
        assert_eq!(model.next_try(), None, "one at a time");
        model.tried(waits(Some(true)));
        assert_eq!(line(&model), CHECKING, "the answer is for `true`");
        assert_eq!(model.next_try(), Some(Some("false".into())));
        model.tried(waits(Some(false)));
        assert_eq!((line(&model).as_str(), model.next_try()), (DOESNT_MATCH, None));
        // An answer that nothing asked for changes nothing.
        model.tried(RuleTried::Gone);
        assert!(model.answers());
    }

    #[test]
    fn a_replaced_try_is_due_again_and_a_failed_one_is_not() {
        let mut model = opened();
        model.set_filter("true");
        model.next_try();
        model.not_tried(&format!("session 3: {RULE_TRY_REPLACED}"));
        assert_eq!(model.next_try(), Some(Some("true".into())));
        model.not_tried("the server can't be reached");
        assert_eq!(model.next_try(), None);
        assert_eq!(line(&model), "Couldn't check against this request: the server can't be reached.");
        assert!(model.can_save());
    }

    #[test]
    fn a_request_that_is_gone_or_lost_says_why_and_saves() {
        for (tried, offers, status, button) in [
            (RuleTried::Gone, "The request no longer waits, so there are no suggestions.", NOT_WAITING, "Save"),
            (RuleTried::Lost, "The request can't be read again, so there are no suggestions.", NOT_KEPT, "Save and Allow Once"),
        ] {
            let mut model = Model::new(None);
            model.next_try();
            model.tried(tried);
            assert_eq!((model.offers(), model.next_try()), (Offers::None(offers), None));
            model.set_filter("true");
            assert_eq!((line(&model).as_str(), model.can_save(), model.save_label()), (status, true, button));
            assert_eq!(model.next_try(), None);
        }
        let mut model = opened();
        model.request_answered();
        assert_eq!((model.save_label(), model.answers()), ("Save", false));
    }

    #[test]
    fn a_filter_that_only_the_server_refuses_shows_its_reason_and_isnt_saved() {
        let mut model = opened();
        model.set_filter("true");
        model.next_try();
        model.tried(RuleTried::Refused { why: "it is too new".into() });
        assert_eq!(error(&model), "The server can't read this: it is too new.");
        assert_eq!((model.can_save(), model.rule(), model.next_try()), (false, None, None));
        model.set_filter("false");
        assert!(model.can_save(), "another filter");
    }

    #[test]
    fn an_invalid_filter_says_where_and_is_not_sent() {
        let mut model = opened();
        model.set_filter(".command | test(\"a\")");
        assert_eq!(error(&model), "`test` isn't something a rule can use (at 12).");
        assert_eq!((model.can_save(), model.next_try()), (false, None));
        model.set_filter("def f: f; f");
        assert!(error(&model).starts_with("`def` isn't something a rule can use"), "{}", error(&model));
        // Invalid from the start, it still asks for the suggestions.
        let mut model = Model::new(None);
        model.set_filter("(");
        assert_eq!(model.next_try(), Some(None));
    }

    #[test]
    fn a_warning_stops_nothing() {
        let mut model = opened();
        assert!(model.warnings().is_empty());
        model.set_filter(".command | startswith(\"cargo test\")");
        let warnings = model.warnings().join(" ");
        assert!(warnings.contains("`runs`"), "{warnings}");
        assert!(model.can_save());
    }

    #[test]
    fn the_rule_takes_a_name_only_when_one_is_typed_and_a_failure_shows_until_a_change() {
        let mut model = opened();
        model.set_filter("true");
        assert_eq!(model.rule(), Some((None, "true".into())));
        model.set_name("  ");
        assert_eq!(model.rule(), Some((None, "true".into())));
        model.set_name(" tests ");
        assert_eq!(model.rule(), Some((Some("tests".into()), "true".into())));
        model.save_failed("the disk is full".into());
        assert_eq!(model.failure(), Some("the disk is full"));
        model.set_save_in(SaveIn::EveryAgent);
        assert_eq!((model.failure(), model.save_in()), (None, SaveIn::EveryAgent));
    }

    #[test]
    fn a_filter_written_by_hand_loses_the_requests_name_and_keeps_a_typed_one() {
        let offered = || {
            let mut model = Model::new(Some("cargo test"));
            assert_eq!(model.next_try(), Some(None));
            let allows = RuleAllows::ThisCommand;
            model.tried(RuleTried::Waits { suggestions: vec![RuleSuggestion { allows, filter: "true".into() }], would_allow: None, command: None });
            model
        };
        let mut model = offered();
        model.choose(0);
        assert_eq!(model.rule(), Some((Some("cargo test".into()), "true".into())), "a suggestion is about the request");
        model.set_filter(".kind == \"execute\"");
        assert_eq!(model.rule(), Some((None, ".kind == \"execute\"".into())));
        model.set_filter(" ");
        assert_eq!(model.name(), "cargo test", "nothing is written");
        model.set_filter("false");
        model.choose(0);
        assert_eq!(model.name(), "cargo test");

        for typed in ["mine", ""] {
            let mut model = offered();
            model.set_name(typed);
            model.set_filter("false");
            assert_eq!(model.name(), typed);
            model.choose(0);
            assert_eq!(model.name(), typed, "what was typed stays");
        }
    }

    /// "Codex on Windows" (`agents-rules-joined-commands`, task 6.3): the name
    /// is the command as rules see it. An answer without one leaves it, and so
    /// does a name that was typed.
    #[test]
    fn the_name_is_the_command_that_rules_see() {
        let tried = |command: Option<&str>| RuleTried::Waits { suggestions: Vec::new(), would_allow: None, command: command.map(str::to_owned) };
        let wrapped = "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command 'Get-Content notes.txt'";
        let mut model = Model::new(Some(wrapped));
        let whole = model.name().to_owned();
        model.next_try();
        model.tried(tried(None));
        assert_eq!(model.name(), whole, "an older server, or a command with no wrapper");

        let mut model = Model::new(Some(wrapped));
        model.next_try();
        model.tried(tried(Some("Get-Content notes.txt")));
        assert_eq!(model.name(), "Get-Content notes.txt");
        // A later answer that leaves it out takes nothing back, and a filter
        // written by hand has no such name.
        model.set_filter("true");
        assert_eq!(model.name(), "");
        assert_eq!(model.next_try(), Some(Some("true".into())));
        model.tried(tried(None));
        model.set_filter("");
        assert_eq!(model.name(), "Get-Content notes.txt");
        let mut model = Model::new(Some(wrapped));
        model.next_try();
        model.tried(tried(Some("a\u{202e}\nb")));
        assert_eq!(model.name(), "a\u{27e8}U+202E\u{27e9} \u{21b5} b", "as a subject is written");

        for typed in ["mine", ""] {
            let mut model = Model::new(Some(wrapped));
            model.next_try();
            model.set_name(typed);
            model.tried(tried(Some("Get-Content notes.txt")));
            assert_eq!(model.name(), typed);
        }
    }

    #[test]
    fn the_name_starts_as_the_subject_cleaned_on_one_line_and_cut() {
        assert_eq!(Model::new(None).name(), "");
        for (subject, name) in [
            ("cargo test", "cargo test"),
            ("  a\tb\r\nc  ", "a b \u{21b5} c"),
            ("a\u{7}\u{202e}\u{200b}\u{2066}b", "a\u{27e8}U+0007\u{27e9}\u{27e8}U+202E\u{27e9}\u{27e8}U+200B\u{27e9}\u{27e8}U+2066\u{27e9}b"),
            ("   ", ""),
        ] {
            assert_eq!(Model::new(Some(subject)).name(), name, "{subject:?}");
            assert!(name.is_empty() || is_name(name), "{name:?}");
        }
        let long = Model::new(Some(&"\u{e9}".repeat(200)));
        assert_eq!((long.name().chars().count(), is_name(long.name())), (NAME, true));
    }

    #[test]
    fn a_label_cleans_the_agents_text_and_counts_the_files() {
        let tool = RuleAllows::ThisTool { server: "git\u{202e}hub".into(), tool: format!("a\nb{}", "x".repeat(200)) };
        let shown = label(&suggestion(tool, ""));
        assert!(!shown.contains('\u{202e}') && !shown.contains('\n') && shown.contains('\u{2026}'), "{shown}");
        let one = suggestion(RuleAllows::ChangeFiles, ".kind == \"edit\" and (.paths | all(. == \"/w/a\"))");
        let two = suggestion(RuleAllows::ReadFiles, ".paths | all(. == \"/w/a\" or . == \"/w/b\")");
        assert_eq!((label(&one).as_str(), label(&two).as_str()), ("Any change to this file", "Reading these files"));
    }

    /// Each command of a joined one is named with what it may have.
    #[test]
    fn a_label_names_every_part() {
        let parts = |each: &[(&str, bool)]| {
            let each = each.iter().map(|(words, short)| AllowedCommand { words: (*words).to_owned(), short: *short }).collect();
            label(&suggestion(RuleAllows::Parts { each }, ""))
        };
        assert_eq!(
            parts(&[("cargo build", true), ("cargo test", true)]),
            "cargo build and cargo test, with any arguments but long options and paths, in the session's directory"
        );
        assert_eq!(parts(&[("ls", false), ("pwd", false)]), "ls and pwd, with any arguments, in the session's directory");
        assert_eq!(parts(&[("ls", false), ("pwd", false), ("wc", false)]), "ls, pwd, and wc, with any arguments, in the session's directory");
        assert_eq!(
            parts(&[("cargo test", true), ("ls", false)]),
            "ls, with any arguments, and cargo test, with any but long options and paths, in the session's directory"
        );
    }
}
