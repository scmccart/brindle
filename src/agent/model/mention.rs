//! File mentions (OpenSpec change `agents-file-mentions`, design decisions
//! 6 to 8 and 11): the searches a zone asks the terminal server for as an
//! `@` word is typed, the rows its latest answer gives, and what choosing
//! one does to the draft.
//!
//! A zone has at most one search in flight ([`Asking`]): the latest query
//! typed while one waits is asked when its answer comes, and a query
//! already asked isn't asked again until it changes. The rows are the
//! latest answer's paths that still match the query typed, so the list
//! doesn't blink out between keys. A search that couldn't go or was
//! refused shows nothing: the `@` stays text.

use brindle_ui::filter::fuzzy_match;

use crate::agent::commands::{Completion, Pick, Stage, Suggestion};
use crate::agent::mentions::{self, Mention};
use brindle_remote_protocol::RequestId;

use super::attach::Draft;
use super::options::KeyOutcome;
use super::{ChatModel, NotSent};

/// The zone's search with the server (decision 7). A query behind exists
/// only while one waits (`types R1`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Asking {
    #[default]
    Idle,
    /// `query` was asked as `req`, and isn't answered yet.
    Waiting { req: RequestId, query: String },
    /// As `Waiting`, with `next` typed since: asked when `req` is answered.
    Behind { req: RequestId, query: String, next: String },
}

/// The latest answer: the query it answers, its paths best first, and
/// whether a bound stopped the search.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    query: String,
    paths: Vec<String>,
    partial: bool,
}

/// What a zone knows of its mentions: the search in flight, the next
/// query to ask, the last one asked, the latest answer, and where a
/// dismissed mention word starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Mentions {
    asking: Asking,
    /// A query to ask now, which the shell takes ([`ChatModel::take_search`]).
    due: Option<String>,
    /// The query last asked or due, not asked again until it changes.
    asked: Option<String>,
    answer: Option<Answer>,
    /// Escape closed the list of the mention word starting at this byte.
    dismissed: Option<usize>,
}

impl Mentions {
    /// The zone's session is a new one: no search is in flight, and the
    /// next mention asks again (its directory may differ).
    pub(super) fn new_session(&mut self) {
        *self = Self { dismissed: self.dismissed, ..Self::default() };
    }

    /// The mention under the cursor is now `mention` (`None`: none, or the
    /// slash list shows): a changed query is asked, or waits behind the one
    /// in flight; a dismissal ends with its word.
    fn follow(&mut self, mention: Option<&Mention>) {
        if self.dismissed.is_some() && self.dismissed != mention.map(|mention| mention.range.start) {
            self.dismissed = None;
        }
        let Some(mention) = mention else {
            // Nothing typed waits behind the search in flight.
            if let Asking::Behind { req, query, .. } = &self.asking {
                self.asking = Asking::Waiting { req: *req, query: query.clone() };
            }
            return;
        };
        let wanted = &mention.query;
        self.asking = match std::mem::take(&mut self.asking) {
            Asking::Idle => {
                if self.asked.as_ref() != Some(wanted) {
                    self.due = Some(wanted.clone());
                    self.asked = Some(wanted.clone());
                }
                Asking::Idle
            }
            Asking::Waiting { req, query } | Asking::Behind { req, query, .. } if &query == wanted => {
                Asking::Waiting { req, query }
            }
            Asking::Waiting { req, query } | Asking::Behind { req, query, .. } => {
                Asking::Behind { req, query, next: wanted.clone() }
            }
        };
    }

    /// The search `req` ended (answered, refused or lost): the query behind
    /// it, if any, is due. False when `req` isn't the search in flight.
    fn ended(&mut self, req: RequestId) -> bool {
        match std::mem::take(&mut self.asking) {
            Asking::Waiting { req: asked, .. } if asked == req => true,
            Asking::Behind { req: asked, next, .. } if asked == req => {
                self.asked = Some(next.clone());
                self.due = Some(next);
                true
            }
            other @ (Asking::Idle | Asking::Waiting { .. } | Asking::Behind { .. }) => {
                self.asking = other;
                false
            }
        }
    }

    /// The rows for `mention`: the latest answer's paths that match its
    /// query, all of them when the answer is for that query. `None` with
    /// no row, or while the list is dismissed.
    fn completion(&self, mention: &Mention) -> Option<Completion> {
        if self.dismissed == Some(mention.range.start) {
            return None;
        }
        let answer = self.answer.as_ref()?;
        let exact = answer.query == mention.query;
        let items: Vec<Suggestion> = answer
            .paths
            .iter()
            .filter(|path| exact || fuzzy_match(&mention.query, path))
            .map(|path| Suggestion {
                label: path.clone(),
                hint: None,
                description: None,
                pick: Pick::File { path: path.clone() },
                on: false,
            })
            .collect();
        (!items.is_empty()).then(|| Completion {
            stage: Stage::Files { partial: answer.partial },
            query: mention.query.clone(),
            range: mention.range.clone(),
            items,
            highlighted: 0,
            groups: crate::agent::commands::Groups::None,
        })
    }
}

impl ChatModel {
    /// The mention under the draft's cursor, unless the slash list shows.
    pub(super) fn follow_mention(&mut self, slash_shows: bool) -> Option<Completion> {
        let mention = if slash_shows { None } else { mentions::word(&self.draft.0, self.draft.1) };
        // The word of a file already attached (a chosen one's, with the
        // cursor back on it) lists nothing: enter there sends, and doesn't
        // attach the file again.
        let mention = mention.filter(|mention| !self.names_attached(&mention.query));
        self.mentions.follow(mention.as_ref());
        mention.and_then(|mention| self.mentions.completion(&mention))
    }

    /// Whether every `@` word of the draft that is `name` has a link of
    /// that name attached. One word more than there are links asks for
    /// another file of the name (a second `mod.rs`).
    fn names_attached(&self, name: &str) -> bool {
        let linked = |draft: &Draft| match draft {
            Draft::Link { name: linked, .. } => linked == name,
            Draft::Text { .. } | Draft::Image { .. } => false,
        };
        let links = self.attachments().iter().filter(|attached| linked(&attached.draft)).count();
        links > 0 && mentions::naming(&self.draft.0, name) <= links
    }

    /// A search to send now: the shell sends it and says how
    /// ([`ChatModel::searched`]).
    pub fn take_search(&mut self) -> Option<String> {
        self.mentions.due.take()
    }

    /// The search for `query` was sent as `outcome`'s request, or couldn't
    /// go: then nothing shows, and the next change of the query asks again
    /// (an upgraded core may offer it; a session still starting may run).
    pub fn searched(&mut self, query: String, outcome: Result<RequestId, NotSent>) {
        match outcome {
            Ok(req) => self.mentions.asking = Asking::Waiting { req, query },
            Err(why) => {
                self.mentions.answer = None;
                self.refresh_completion();
                match why {
                    // Asked again once the text changes (after the
                    // refresh, which would ask at once).
                    NotSent::Starting | NotSent::LinkDown => self.mentions.asked = None,
                    NotSent::Gone | NotSent::NotOffered => {}
                }
            }
        }
    }

    /// Whether `request` is the zone's search in flight.
    pub fn is_search(&self, request: RequestId) -> bool {
        match &self.mentions.asking {
            Asking::Waiting { req, .. } | Asking::Behind { req, .. } => *req == request,
            Asking::Idle => false,
        }
    }

    /// The search `request` failed (refused, or lost with the link): its
    /// rows go, silently, and a query behind it is due. True when it was
    /// the zone's search, and the list changed or may have.
    pub fn search_failed(&mut self, request: RequestId) -> bool {
        if !self.mentions.ended(request) {
            return false;
        }
        self.mentions.answer = None;
        self.refresh_completion();
        true
    }

    /// `AGENT_FILES` answering `request`: taken while a mention shows, the
    /// list then following it; a query behind it is due. True when the
    /// list changed.
    pub fn files_found(&mut self, request: RequestId, query: String, paths: Vec<String>, partial: bool) -> bool {
        if !self.mentions.ended(request) {
            return false;
        }
        let showing = mentions::word(&self.draft.0, self.draft.1).is_some();
        self.mentions.answer = showing.then_some(Answer { query, paths, partial });
        if !showing {
            // Dropped: the query is asked again when it is typed again.
            self.mentions.asked = None;
        }
        let before = self.completion.clone();
        self.refresh_completion();
        before != self.completion
    }

    /// Escape on the files list: closed until the text stops being that
    /// mention word.
    pub(super) fn dismiss_mention(&mut self, start: usize) {
        self.mentions.dismissed = Some(start);
        self.completion = None;
    }

    /// The file `path` chosen from the list over the word `range`: a link
    /// attachment added, as Attach File adds, and the word written out as
    /// the file's name, as the link has it (OpenSpec change
    /// `agents-mention-keeps-name`). A refusal (a ninth attachment) keeps
    /// the text, its words for the notice line.
    pub(super) fn take_file(&mut self, path: &str, range: std::ops::Range<usize>) -> KeyOutcome {
        let link = Draft::link(path);
        let name = link.name().to_string();
        if let Err(refusal) = self.attach(link) {
            return KeyOutcome::Refused(refusal.text(path));
        }
        let (text, cursor) = mentions::complete(&self.draft.0, range, &name);
        self.typed(&text, cursor, false);
        KeyOutcome::Text(text, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::*;
    use crate::agent::commands::{CompletionKey, Stage};
    use crate::agent::transcript::MAX_ATTACHMENTS;

    /// A zone with the draft `text`, the cursor at its end.
    fn typing(zone: &mut Zone, text: &str) {
        zone.model.typed(text, text.len(), false);
    }

    fn rows(zone: &Zone) -> Vec<String> {
        zone.model.completion().map(|c| c.items.iter().map(|item| item.label.clone()).collect()).unwrap_or_default()
    }

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|path| path.to_string()).collect()
    }

    /// `agents-file-mentions` 4.3: one search at a time, the latest query
    /// waiting behind it, a query asked once, and the rows filtered while
    /// the next answer comes.
    #[test]
    fn searches_follow_the_typing_one_at_a_time() {
        let mut zone = with_lists();
        typing(&mut zone, "fix @");
        assert_eq!(zone.model.take_search().as_deref(), Some(""));
        assert_eq!(zone.model.take_search(), None, "taken once");
        zone.model.searched(String::new(), Ok(7));
        assert!(zone.model.is_search(7));
        typing(&mut zone, "fix @m");
        typing(&mut zone, "fix @ma");
        assert_eq!(zone.model.take_search(), None, "one in flight");
        assert!(zone.model.files_found(7, String::new(), paths(&["Cargo.toml", "src/main.rs", "docs/main.md"]), false));
        assert_eq!(zone.model.take_search().as_deref(), Some("ma"), "the latest behind it");
        assert_eq!(rows(&zone), ["src/main.rs", "docs/main.md"], "the old answer, filtered");
        zone.model.searched("ma".into(), Ok(8));
        assert!(!zone.model.is_search(7));
        assert!(!zone.model.files_found(7, "x".into(), paths(&["x"]), false), "a stale answer is dropped");
        assert!(zone.model.files_found(8, "ma".into(), paths(&["src/main.rs", "src/agent/mail.rs"]), true));
        assert_eq!(rows(&zone), ["src/main.rs", "src/agent/mail.rs"]);
        let completion = zone.model.completion().unwrap();
        assert_eq!(completion.stage, Stage::Files { partial: true });
        assert_eq!(completion.range, 4..7);
        // The same query isn't asked again; a changed one is, at once.
        typing(&mut zone, "fix @ma ");
        typing(&mut zone, "fix @ma");
        assert_eq!(zone.model.take_search(), None);
        typing(&mut zone, "fix @mai");
        assert_eq!(zone.model.take_search().as_deref(), Some("mai"));
    }

    #[test]
    fn a_query_typed_back_to_the_one_in_flight_waits_for_it_alone() {
        let mut zone = with_lists();
        typing(&mut zone, "@a");
        zone.model.take_search();
        zone.model.searched("a".into(), Ok(1));
        typing(&mut zone, "@ab");
        typing(&mut zone, "@a");
        zone.model.files_found(1, "a".into(), paths(&["a.rs"]), false);
        assert_eq!(zone.model.take_search(), None);
        assert_eq!(rows(&zone), ["a.rs"]);
        // Leaving the mention drops the query behind, and an answer then
        // shows nothing.
        typing(&mut zone, "@ab");
        zone.model.take_search();
        zone.model.searched("ab".into(), Ok(2));
        typing(&mut zone, "@abc");
        typing(&mut zone, "plain");
        assert!(!zone.model.files_found(2, "ab".into(), paths(&["ab.rs"]), false));
        assert_eq!(zone.model.take_search(), None);
        typing(&mut zone, "@ab");
        assert!(rows(&zone).is_empty(), "the answer came while no mention showed");
        assert_eq!(zone.model.take_search().as_deref(), Some("ab"), "so it is asked again");
    }

    /// Decision 8 and 11: a search not offered, unsent or refused shows
    /// nothing, and a changed query asks again.
    #[test]
    fn a_search_that_fails_shows_nothing() {
        let mut zone = with_lists();
        typing(&mut zone, "@m");
        zone.model.take_search();
        zone.model.searched("m".into(), Err(NotSent::NotOffered));
        assert!(zone.model.completion().is_none());
        assert_eq!(zone.model.refusal(), None, "silent");
        typing(&mut zone, "@ma");
        assert_eq!(zone.model.take_search().as_deref(), Some("ma"));
        zone.model.searched("ma".into(), Ok(3));
        typing(&mut zone, "@mai");
        assert!(zone.model.search_failed(3));
        assert_eq!(zone.model.take_search().as_deref(), Some("mai"), "the query behind is asked");
        assert!(!zone.model.search_failed(3), "not the zone's search any more");
        assert_eq!(zone.model.refusal(), None);
        zone.model.searched("mai".into(), Err(NotSent::LinkDown));
        typing(&mut zone, "@mai ");
        typing(&mut zone, "@mai");
        assert_eq!(zone.model.take_search().as_deref(), Some("mai"), "asked again once the link may be back");
    }

    /// A new session (a restart, a respawn) forgets a search still in
    /// flight, whose answer may never come, and asks again.
    #[test]
    fn a_new_session_forgets_the_search_in_flight() {
        let mut zone = with_lists();
        typing(&mut zone, "@ma");
        zone.model.take_search();
        zone.model.searched("ma".into(), Ok(4));
        zone.model.session_running();
        assert!(!zone.model.is_search(4));
        typing(&mut zone, "@ma ");
        typing(&mut zone, "@ma");
        assert_eq!(zone.model.take_search().as_deref(), Some("ma"));
    }

    /// Decision 7: the slash list comes first, and an address is no
    /// mention.
    #[test]
    fn the_slash_list_and_addresses_ask_for_no_files() {
        let mut zone = with_lists();
        typing(&mut zone, "/co");
        assert_eq!(zone.model.take_search(), None);
        typing(&mut zone, "mail me@example.com");
        assert_eq!(zone.model.take_search(), None);
    }

    /// Decision 6 and 7's keys: up and down move, enter and tab take a
    /// file (a link attached, the word written out as its name), escape
    /// dismisses until the word changes, a press takes a row, and a ninth
    /// attachment is refused with the text kept.
    #[test]
    fn a_chosen_file_becomes_a_link_and_its_name_stays_in_the_text() {
        let mut zone = with_lists();
        // The draft `text` with the cursor at `cursor`, its search answered
        // when one is asked (else the last answer stands).
        let found = |zone: &mut Zone, text: &str, cursor: usize, req| {
            zone.model.typed(text, cursor, false);
            if let Some(query) = zone.model.take_search() {
                zone.model.searched(query.clone(), Ok(req));
                zone.model.files_found(req, query, paths(&["src/main.rs", "docs/main.md"]), false);
            }
        };
        found(&mut zone, "fix @ma now", 7, 1);
        assert_eq!(rows(&zone), ["src/main.rs", "docs/main.md"]);
        assert_eq!(zone.model.completion_key(CompletionKey::Down), Some(KeyOutcome::Redraw));
        assert_eq!(zone.model.completion_key(CompletionKey::Down), Some(KeyOutcome::Redraw));
        assert_eq!(zone.model.completion().map(|c| c.highlighted), Some(0), "wrapped");
        assert_eq!(
            zone.model.completion_key(CompletionKey::Enter),
            Some(KeyOutcome::Text("fix @main.rs now".into(), 13))
        );
        assert_eq!(zone.model.drafts(), [Draft::link("src/main.rs")]);
        assert!(zone.model.completion().is_none());
        // Back on the word: its file is attached, so nothing is listed.
        typing(&mut zone, "fix @main.rs");
        assert_eq!((zone.model.take_search(), zone.model.completion()), (None, None));
        // The name once more asks for another file of that name.
        typing(&mut zone, "fix @main.rs and @main.rs");
        assert_eq!(zone.model.take_search().as_deref(), Some("main.rs"));
        zone.model.searched("main.rs".into(), Ok(5));
        zone.model.files_found(5, "main.rs".into(), paths(&["src/main.rs"]), false);
        assert_eq!(rows(&zone), ["src/main.rs"]);

        found(&mut zone, "@ma", 3, 2);
        assert_eq!(rows(&zone), ["src/main.rs", "docs/main.md"], "the last answer, for this query");
        assert_eq!(zone.model.completion_key(CompletionKey::Escape), Some(KeyOutcome::Redraw));
        assert!(zone.model.completion().is_none());
        typing(&mut zone, "@mai");
        assert!(zone.model.completion().is_none(), "dismissed while it is that word");
        typing(&mut zone, "x @ma");
        zone.model.take_search();
        zone.model.searched("ma".into(), Ok(3));
        zone.model.files_found(3, "ma".into(), paths(&["docs/main.md"]), false);
        assert_eq!(rows(&zone), ["docs/main.md"], "another word lists again");
        assert_eq!(zone.model.suggestion_pressed("docs/main.md"), Some(KeyOutcome::Text("x @main.md ".into(), 11)));
        assert_eq!(zone.model.completion_key(CompletionKey::Tab), None, "no list");

        for n in 2..MAX_ATTACHMENTS {
            zone.model.attach(Draft::link(&format!("f{n}"))).unwrap();
        }
        found(&mut zone, "see @ma", 7, 4);
        assert_eq!(
            zone.model.completion_key(CompletionKey::Tab),
            Some(KeyOutcome::Refused(format!("a prompt takes at most {MAX_ATTACHMENTS} attachments")))
        );
        assert_eq!(zone.model.drafts().len(), MAX_ATTACHMENTS);
        assert!(zone.model.completion().is_some(), "the text and its list kept");
    }

    /// Decision 7: a prompt sent with a typed-out mention sends its text
    /// as typed, with no attachment.
    #[test]
    fn nothing_is_attached_without_a_choice() {
        let mut zone = with_lists();
        typing(&mut zone, "read @src/main.rs");
        assert_eq!(zone.model.submit("read @src/main.rs", false), Submit::Send("read @src/main.rs".into()));
        assert!(zone.model.drafts().is_empty());
    }

    /// Decision 13: the dump's line for the files list.
    #[test]
    fn the_files_list_dumps_its_line_and_rows() {
        let mut zone = with_lists();
        typing(&mut zone, "@ma");
        zone.model.take_search();
        zone.model.searched("ma".into(), Ok(1));
        zone.model.files_found(1, "ma".into(), paths(&["src/main.rs"]), true);
        let lines = zone.model.completion().unwrap().lines();
        assert_eq!(lines, "--- completion files query=\"ma\" highlighted=0 partial\nsrc/main.rs\n");
        zone.model.searched("ma".into(), Ok(2));
        zone.model.files_found(2, "ma".into(), paths(&["src/main.rs"]), false);
        assert_eq!(zone.model.completion().unwrap().lines(), "--- completion files query=\"ma\" highlighted=0\nsrc/main.rs\n");
    }
}
