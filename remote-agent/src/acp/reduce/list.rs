use brindle_remote_protocol::RequestId;
use brindle_remote_protocol::client::ListedConversation;
use brindle_term_core::directory::same_dir;
use brindle_term_core::shell_integration::PathStyle;
use brindle_transcript::clean;

use crate::acp::forms::{Failure, ListStage, ListedRow, Listing};

use super::lifecycle::{Phase, Start};
use super::login::AfterLogin;
use super::text::session_title;
use super::{Answer, Moment, Refused, Step};

/// The most conversations a list's answer gives (`agents-session-list`
/// decision 2); the rest are dropped, the agent's cursor kept.
pub const MAX_LISTED: usize = 256;
/// The longest listed conversation id kept, in bytes: one longer is left
/// out, since a cut id would name another conversation.
pub const MAX_LISTED_ID: usize = 1024;
/// The longest last-active time kept, in bytes: a longer one is left out.
pub const MAX_LISTED_TIME: usize = 64;
/// The longest cursor taken or passed on, in bytes: 16 KiB, since
/// codex-acp's cursors carry the whole index position (OpenSpec change
/// `agents-air-session-management`, decision 13).
pub const MAX_CURSOR: usize = 16 * 1024;
/// The longest cursor a client may pass, in bytes: a [`ListCursor`] holding
/// a [`MAX_CURSOR`] agent cursor, with room for its prefix and skip
/// (OpenSpec change `agents-bounds-no-silent-loss`, decision 10).
pub const MAX_LIST_CURSOR: usize = MAX_CURSOR + 32;

/// Brindle's own list cursor, which a client passes back unread
/// (`agents-bounds-no-silent-loss`, decision 10): the agent's cursor that
/// produced a page (none for its first) and how many of that page's rows
/// were already served. It lets a page past [`MAX_LISTED`] be read on
/// from where the last reply stopped, the core keeping no list.
///
/// Its fields are private (`types R11`): an agent cursor it holds is never
/// empty and within [`MAX_CURSOR`], so every cursor encodes to one that
/// parses back to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListCursor {
    agent: Option<String>,
    skip: u32,
}

impl ListCursor {
    /// The prefix of every encoded cursor, naming its shape.
    const PREFIX: &str = "b1:";

    /// A cursor reading the agent's page asked with `agent` from its row
    /// `skip`; an empty agent cursor or one past [`MAX_CURSOR`] is none,
    /// as [`page`] keeps the agent's.
    pub fn new(agent: Option<String>, skip: u32) -> Self {
        Self {
            agent: agent.filter(|cursor| !cursor.is_empty() && cursor.len() <= MAX_CURSOR),
            skip,
        }
    }

    /// The cursor as the client gets it: `b1:<skip>:<agent cursor>`, the
    /// agent's cursor empty when there is none (a kept one never is).
    pub fn encode(&self) -> String {
        format!("{}{}:{}", Self::PREFIX, self.skip, self.agent.as_deref().unwrap_or(""))
    }

    /// A client's cursor, read back: one this session's replies give, or
    /// [`Refused::BadCursor`]; past [`MAX_LIST_CURSOR`] bytes it is refused
    /// by its length first.
    pub fn parse(text: &str) -> Result<Self, Refused> {
        if text.len() > MAX_LIST_CURSOR {
            return Err(Refused::TooLongToList {
                what: "cursor",
                len: text.len(),
            });
        }
        let (skip, agent) = text
            .strip_prefix(Self::PREFIX)
            .and_then(|rest| rest.split_once(':'))
            .ok_or(Refused::BadCursor)?;
        if skip.is_empty() || !skip.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Refused::BadCursor);
        }
        let skip = skip.parse::<u32>().map_err(|_| Refused::BadCursor)?;
        if agent.len() > MAX_CURSOR {
            return Err(Refused::BadCursor);
        }
        Ok(Self::new(Some(agent.to_owned()), skip))
    }
}

/// A page of the agent's conversations for a client's list, bounded and
/// cleaned, in the agent's order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub conversations: Vec<ListedConversation>,
    /// Where the next page starts, which the client gets encoded.
    pub next: Option<ListCursor>,
    /// The agent's entries left out as unreadable, from the page's `skip`
    /// on, for the core's log.
    pub unreadable: usize,
    /// Whether the page came from the agent's AIR index, which says each
    /// row's archive, state and last prompt (decision 8).
    pub index: bool,
}

/// The answer to a client's list request `req`: a page, or why there is
/// none, as the `ERROR`'s text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAnswer {
    pub req: RequestId,
    pub result: Result<Page, String>,
}

impl Step<'_> {
    /// A list out when the agent stops being read is never answered: its
    /// client is told `why` (`agents-session-list` decision 11).
    pub(super) fn drop_list(&mut self, why: String) {
        if let Some(req) = self.s.rpc.forget_list() {
            self.out.listed = Some(ListAnswer {
                req,
                result: Err(why),
            });
        }
    }

    /// `AGENT_LIST` (decision 2): taken while the agent is ready or
    /// choosing and offers a list, one at a time; the answer comes as
    /// [`Output::listed`].
    pub(super) fn list(&mut self, req: RequestId, cursor: Option<String>, archived: bool) -> Result<(), Refused> {
        match &self.s.phase {
            Phase::Ready { .. } | Phase::Choosing { .. } => {}
            Phase::Spawning { .. }
            | Phase::Initializing { .. }
            | Phase::Creating { .. }
            | Phase::Resuming { .. }
            | Phase::Loading { .. }
            | Phase::Applying { .. }
            | Phase::LoginRequired(_)
            | Phase::LoggingIn { .. }
            | Phase::Restarting { .. }
            | Phase::Refused
            | Phase::Broken
            | Phase::Exited
            | Phase::Lost => return Err(self.readiness().err().unwrap_or(Refused::NotReady)),
        }
        if !self.s.lists {
            return Err(Refused::NotOffered);
        }
        // Only AIR's index tells the archived apart (OpenSpec change
        // `agents-air-session-management`, decision 8): with it every list
        // names its scope; without, an archived one is refused.
        if archived && !self.s.air.index {
            return Err(Refused::ArchivedNotOffered);
        }
        if self.s.rpc.listing().is_some() {
            return Err(Refused::ListBusy);
        }
        // Parsed at the boundary (`types R6`): only a cursor a reply gave.
        let cursor = cursor.as_deref().map(ListCursor::parse).transpose()?.unwrap_or_default();
        let index = self.s.air.index.then_some(if archived {
            ListStage::Archived
        } else {
            ListStage::Unarchived
        });
        let line = self.s.rpc.list(req, &self.s.cwd, cursor.agent.as_deref(), cursor.skip, index);
        self.out.stdin.extend(line);
        // The list itself isn't kept (flag 4), but the id it took is: a
        // restored session never sends another request under it, so the
        // agent's late answer is to no request.
        self.mark(Moment::BeforeRequest);
        Ok(())
    }

    /// The agent's answer to the list for `req`, asked with `asked`: the
    /// session's directory's conversations from its `skip` on, bounded; or
    /// its error, a login it needs included, which a choosing or ready
    /// agent then waits for as for any request.
    pub(super) fn listed(&mut self, req: RequestId, asked: ListCursor, result: Answer<'_>) {
        let result = match result {
            Answer::Result(value) => match self.s.rpc.dialect().list_result(&value) {
                Ok(listing) => Ok(Page {
                    index: self.s.air.index,
                    ..page(listing, &asked, &self.s.cwd, self.s.style)
                }),
                Err(_) => Err("the agent's answer to the list isn't one Brindle can read".to_owned()),
            },
            // A choosing agent waits for the login, then chooses again
            // (decision 1); a ready one keeps its conversation, and its
            // next prompt finds the login needed as any prompt would.
            Answer::Error(error) if self.s.rpc.dialect().failure(error) == Failure::AuthRequired => {
                if let Phase::Choosing { greeting } = &self.s.phase {
                    let greeting = greeting.clone();
                    self.login_required(error, greeting, AfterLogin::Start(Start::Choose));
                }
                Err(Refused::LoginRequired.to_string())
            }
            Answer::Error(error) => Err(format!(
                "the agent couldn't list its conversations: {}",
                clean(&error.message)
            )),
            Answer::Unread(unread) => Err(format!("the agent's answer to the list {}", unread.cause())),
        };
        self.out.listed = Some(ListAnswer { req, result });
    }
}

/// The page a client gets of the agent's `listing` (`agents-session-list`
/// decision 2): only the conversations in `cwd` (an agent may list every
/// directory's, flag 9), however the agent writes it in the host's `style`
/// ([`same_dir`], OpenSpec change `directory-normalization` decision 5),
/// each with a usable id; at most [`MAX_LISTED`] in the agent's order;
/// titles as [`session_title`] keeps them; a time past
/// [`MAX_LISTED_TIME`] bytes, or holding a control character, left out;
/// and the agent's cursor kept only within [`MAX_CURSOR`] bytes.
///
/// The page reads the agent's rows from `asked.skip` on, each counted
/// whether it is kept or not, and its `next` (`agents-bounds-no-silent-loss`,
/// decision 10) reads on from the row it stopped at while the agent's
/// page has rows left, then from the agent's next page.
pub fn page(listing: Listing, asked: &ListCursor, cwd: &str, style: PathStyle) -> Page {
    let total = listing.rows.len();
    let from = usize::try_from(asked.skip).unwrap_or(usize::MAX).min(total);
    let mut page = Page::default();
    let mut read = from;
    for row in listing.rows.into_iter().skip(from) {
        if page.conversations.len() == MAX_LISTED {
            break;
        }
        read += 1;
        let listed = match row {
            ListedRow::Read(listed) => listed,
            ListedRow::Unreadable => {
                page.unreadable += 1;
                continue;
            }
        };
        if !same_dir(&listed.cwd, cwd, style) {
            continue;
        }
        if listed.id.is_empty() || listed.id.len() > MAX_LISTED_ID || listed.id.chars().any(char::is_control) {
            page.unreadable += 1;
            continue;
        }
        page.conversations.push(ListedConversation {
            id: listed.id,
            title: listed.title.as_deref().and_then(session_title),
            updated: listed.updated.filter(|time| usable_time(time)),
            archived: listed.air.archived,
            state: listed.air.state,
            prompted: listed.air.prompted.filter(|time| usable_time(time)),
        });
    }
    let agent_next = listing.next.filter(|cursor| !cursor.is_empty() && cursor.len() <= MAX_CURSOR);
    page.next = if read < total {
        // A line holds far fewer than `u32::MAX` rows.
        u32::try_from(read).ok().map(|skip| ListCursor {
            agent: asked.agent.clone(),
            skip,
        })
    } else {
        agent_next.map(|agent| ListCursor {
            agent: Some(agent),
            skip: 0,
        })
    };
    page
}

/// Whether a listed time is kept: non-empty, within [`MAX_LISTED_TIME`]
/// bytes, with no control character.
fn usable_time(time: &str) -> bool {
    !time.is_empty() && time.len() <= MAX_LISTED_TIME && !time.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{Activity, Slot, StartStage};

    use super::super::harness::*;
    use super::super::lifecycle::{CANT_CONTINUE, NOT_REPLAYED};
    use super::super::text::MAX_SESSION_TITLE;
    use super::super::*;
    use super::*;

    // --- choosing and listing (agents-session-list) ----------------------

    use crate::acp::forms::Listed;


    #[test]
    fn a_choosing_agent_waits_after_initialize_and_queues_a_prompt_for_the_choice() {
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        agent.step(Input::Spawned);
        let out = agent.feed(&initialized(1, listing_offered()));
        assert!(out.stdin.is_empty(), "nothing after initialize");
        assert_eq!(out.checkpoint, Some(Moment::Started));
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        assert_eq!(*agent.agent_state(), AgentState::Choosing { message: None });
        assert_eq!(agent.activity(), Activity::Idle);
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())), "queued for the conversation chosen");
        assert!(matches!(agent.slot(), Slot::Waiting { .. }));
        assert_eq!(agent.sent_methods(), ["initialize"]);
    }

    #[test]
    fn a_chosen_conversation_continues_by_what_the_agent_offers_into_the_fresh_log() {
        // Offering both, a fresh log loads it, its replay shown.
        let mut agent = Agent::choosing_offering(listing_offered());
        assert_eq!(agent.choose(Some("c7")).reply, Some(Ok(())));
        assert_eq!(*agent.agent_state(), AgentState::starting_in(StartStage::Continuing));
        let load = agent.last("session/load").clone();
        assert_eq!(load["params"]["sessionId"], "c7");
        assert_eq!(load["params"]["cwd"], "/home/u/src");
        let id = load["id"].as_u64().unwrap();
        agent.feed(&result(id, json!({})));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "c7".into() });
        assert_eq!(agent.s.transcript.conversation().map(|c| c.id.as_str()), Some("c7"));
        // Resume-only agents resume it, with the notice that nothing shows.
        let mut resuming = Agent::choosing_offering(json!({"sessionCapabilities": {"resume": {}, "list": {}}}));
        resuming.choose(Some("c8"));
        let resume = resuming.last("session/resume").clone();
        assert_eq!(resume["params"]["sessionId"], "c8");
        resuming.feed(&result(resume["id"].as_u64().unwrap(), json!({})));
        assert_eq!(resuming.notices(), [NOT_REPLAYED]);
    }

    /// A prompt queued while the conversation is still to be chosen goes
    /// out once the chosen one is open, once (`agents-fast-start`).
    #[test]
    fn a_prompt_queued_while_choosing_is_sent_after_the_chosen_conversation_opens() {
        let mut agent = Agent::choosing_offering(listing_offered());
        assert_eq!(agent.prompt("hi").reply, Some(Ok(())));
        assert_eq!(agent.choose(Some("c7")).reply, Some(Ok(())));
        assert!(!agent.sent_methods().contains(&"session/prompt"));
        let id = agent.last("session/load")["id"].as_u64().unwrap();
        agent.feed(&result(id, json!({})));
        assert_eq!(agent.last("session/prompt")["params"]["sessionId"], "c7");
        assert_eq!(agent.sent_methods().iter().filter(|m| **m == "session/prompt").count(), 1);
        assert_eq!(*agent.slot(), Slot::Empty);
    }

    #[test]
    fn a_choice_of_none_starts_a_new_conversation() {
        let mut agent = Agent::choosing_offering(listing_offered());
        assert_eq!(agent.choose(None).reply, Some(Ok(())));
        let id = agent.last("session/new")["id"].as_u64().unwrap();
        agent.feed(&result(id, json!({"sessionId": "n1"})));
        assert_eq!(*agent.s.phase(), Phase::Ready { session: "n1".into() });
    }

    #[test]
    fn a_refused_choice_returns_to_choosing_with_the_agents_reason() {
        let mut agent = Agent::choosing_offering(listing_offered());
        agent.choose(Some("gone"));
        let id = agent.last("session/load")["id"].as_u64().unwrap();
        let out = agent.feed(&error(id, -32002, "no such session"));
        assert!(!out.hang_up, "the agent stays to choose again");
        assert_eq!(
            *agent.agent_state(),
            AgentState::Choosing {
                message: Some("the agent couldn't continue the conversation: no such session".into())
            }
        );
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        // A second choice works.
        assert_eq!(agent.choose(None).reply, Some(Ok(())));
        // An agent offering neither way back says so, and waits too.
        let mut neither = Agent::choosing_offering(json!({"sessionCapabilities": {"list": {}}}));
        assert_eq!(neither.choose(Some("c1")).reply, Some(Ok(())));
        assert_eq!(
            *neither.agent_state(),
            AgentState::Choosing {
                message: Some(CANT_CONTINUE.into())
            }
        );
    }

    #[test]
    fn a_choice_is_refused_unless_the_agent_is_choosing() {
        let mut ready = Agent::ready_offering(listing_offered());
        assert_eq!(ready.choose(None).reply, Some(Err(Refused::NotChoosing)));
        let mut agent = Agent::choosing_offering(listing_offered());
        let long = "x".repeat(MAX_LISTED_ID + 1);
        assert_eq!(
            agent.choose(Some(&long)).reply,
            Some(Err(Refused::TooLongToList {
                what: "conversation id",
                len: MAX_LISTED_ID + 1
            }))
        );
        agent.choose(None);
        assert_eq!(agent.choose(None).reply, Some(Err(Refused::NotChoosing)));
    }

    /// `agents-clear-rename`'s capture request 1: Antigravity 1.5.27 lists
    /// every directory's conversations, its own written `/C:/…`; a Windows
    /// directory matches them in either form, separator or case, and
    /// leaves the other directories' out.
    #[test]
    fn a_windows_directory_matches_its_conversations_however_written() {
        const CAPTURE: &str = include_str!("../../../tests/fixtures/acp/antigravity-1.5.27-two-sessions.log");
        let answer = CAPTURE
            .lines()
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .map(|json| brindle_remote_protocol::serde_json::from_str::<brindle_remote_protocol::serde_json::Value>(json).unwrap())
            .find(|message| message["result"]["sessions"].is_array())
            .expect("the list's answer");
        // Read here as the decoder reads it, which the reducer never names
        // (ports R14): each entry's id, cwd, title and time.
        let rows = answer["result"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sent| Listed {
                id: sent["sessionId"].as_str().unwrap().into(),
                cwd: sent["cwd"].as_str().unwrap().into(),
                title: sent["title"].as_str().map(str::to_owned),
                updated: sent["updatedAt"].as_str().map(str::to_owned),
                ..Listed::default()
            })
            .map(ListedRow::Read)
            .collect();
        let listing = Listing { rows, next: None };
        assert!(listing.rows.len() > 2, "every directory's");
        let cwd = r"C:\Users\user\AppData\Local\Temp\brindle-capture-zf6b87z3";
        let ids: Vec<String> = page(listing, &ListCursor::default(), cwd, PathStyle::Windows)
            .conversations
            .into_iter()
            .map(|listed| listed.id)
            .collect();
        assert_eq!(ids, ["798fc560-2af7-4dc7-95e4-913860810fb4", "08e028ca-6e67-4c12-baae-4f1a10c5b94c"]);
        assert!(same_dir("/C:/Users/u/", r"c:\users\U", PathStyle::Windows));
        assert!(!same_dir("/home/U", "/home/u", PathStyle::Posix), "a Unix path keeps its case");
        assert!(!same_dir("/C:/x", "/c:/x", PathStyle::Posix), "a Linux directory, whatever its shape");
    }

    fn listed_in(id: &str, cwd: &str) -> Listed {
        Listed { id: id.into(), cwd: cwd.into(), ..Listed::default() }
    }

    fn kept(cwds: &[&str], cwd: &str, style: PathStyle) -> Vec<String> {
        let rows = cwds.iter().enumerate().map(|(n, dir)| ListedRow::Read(listed_in(&format!("c{n}"), dir))).collect();
        let listing = Listing { rows, next: None };
        page(listing, &ListCursor::default(), cwd, style).conversations.into_iter().map(|listed| listed.id).collect()
    }

    /// OpenSpec change `directory-normalization`, decision 5: the session's
    /// style decides how a listed directory compares.
    #[test]
    fn a_listed_directory_is_compared_in_the_sessions_style() {
        let windows = [r"c:\TMP\proj\", "C:/tmp/proj", "/C:/tmp/proj", r"C:\tmp\other", r"\\server\share\proj"];
        assert_eq!(kept(&windows, r"C:\tmp\proj", PathStyle::Windows), ["c0", "c1", "c2"]);
        assert_eq!(kept(&[r"\\server\share\proj", "Z:/proj/"], r"Z:\proj", PathStyle::Windows), ["c1"], "a share isn't a drive");
        let posix = ["/home/u/SRC", "/home/u/src/", "/home/u//src", "/home/u/x/../src", "/C:/x"];
        assert_eq!(kept(&posix, "/home/u/src", PathStyle::Posix), ["c1", "c2"]);
        assert_eq!(kept(&["/C:/x", "/c:/x"], "/C:/x", PathStyle::Posix), ["c0"]);
    }

    #[test]
    fn a_list_asks_for_the_sessions_directory_and_answers_with_its_conversations_only() {
        let mut agent = Agent::choosing_offering(listing_offered());
        let out = agent.list(9, Some("b1:0:p1"));
        assert_eq!(out.reply, Some(Ok(())));
        // Its id is kept before it goes, though the list isn't (flag 4).
        assert_eq!(out.checkpoint, Some(Moment::BeforeRequest));
        let list = agent.last("session/list").clone();
        assert_eq!(list["params"], json!({"cwd": "/home/u/src", "cursor": "p1"}));
        let out = agent.feed(&result(
            list["id"].as_u64().unwrap(),
            json!({"sessions": [
                {"sessionId": "a", "cwd": "/home/u/src", "title": "Fix\nthe   build", "updatedAt": "2026-11-26T18:05:00Z"},
                {"sessionId": "b", "cwd": "/elsewhere", "title": "Not here"},
                {"sessionId": "c", "cwd": "/home/u/src/", "updatedAt": "x".repeat(MAX_LISTED_TIME + 1)},
                {"sessionId": "", "cwd": "/home/u/src"}
            ], "nextCursor": "p2"}),
        ));
        let page = listed_ok(&out);
        assert_eq!(out.listed.as_ref().map(|answer| answer.req), Some(9));
        assert_eq!(
            page.conversations,
            [
                ListedConversation {
                    id: "a".into(),
                    title: Some("Fix the build".into()),
                    updated: Some("2026-11-26T18:05:00Z".into()),
                    ..ListedConversation::default()
                },
                ListedConversation {
                    id: "c".into(),
                    title: None,
                    updated: None,
                    ..ListedConversation::default()
                },
            ]
        );
        assert_eq!(page.next, Some(ListCursor { agent: Some("p2".into()), skip: 0 }));
        assert_eq!(page.unreadable, 1);
        // The answer changes nothing in the log.
        assert!(out.events.is_empty());
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
    }

    #[test]
    fn a_list_is_refused_when_not_offered_busy_too_long_or_not_ready() {
        let mut agent = Agent::choosing_offering(both());
        assert_eq!(agent.list(1, None).reply, Some(Err(Refused::NotOffered)));
        let mut agent = Agent::choosing_offering(listing_offered());
        assert_eq!(agent.list(1, None).reply, Some(Ok(())));
        assert_eq!(agent.list(2, None).reply, Some(Err(Refused::ListBusy)));
        let mut ready = Agent::ready_offering(listing_offered());
        let long = "c".repeat(MAX_LIST_CURSOR + 1);
        assert_eq!(
            ready.list(3, Some(&long)).reply,
            Some(Err(Refused::TooLongToList {
                what: "cursor",
                len: MAX_LIST_CURSOR + 1
            }))
        );
        // A cursor no reply gave sends the agent nothing.
        assert_eq!(ready.list(3, Some("p1")).reply, Some(Err(Refused::BadCursor)));
        assert!(!ready.sent_methods().contains(&"session/list"));
        // A ready agent lists too, during a turn included (flag 8).
        ready.turn("one");
        assert_eq!(ready.list(4, None).reply, Some(Ok(())));
        let mut starting = Agent::new();
        starting.step(Input::Spawned);
        assert_eq!(starting.list(5, None).reply, Some(Err(Refused::NotReady)));
    }

    #[test]
    fn a_list_error_is_answered_with_the_agents_words() {
        let mut agent = Agent::choosing_offering(listing_offered());
        agent.list(9, None);
        let id = agent.last("session/list")["id"].as_u64().unwrap();
        let out = agent.feed(&error(id, -32603, "index unavailable"));
        assert_eq!(
            out.listed,
            Some(ListAnswer {
                req: 9,
                result: Err("the agent couldn't list its conversations: index unavailable".into())
            })
        );
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        // An answer Brindle can't read.
        agent.list(10, None);
        let id = agent.last("session/list")["id"].as_u64().unwrap();
        let out = agent.feed(&result(id, json!({"sessions": "none"})));
        assert!(matches!(out.listed, Some(ListAnswer { req: 10, result: Err(_) })));
    }

    /// `agents-bounds-no-silent-loss` task 2.1 and the scenario "A list's
    /// answer too long".
    #[test]
    fn a_list_answer_too_long_or_unreadable_is_an_error_saying_so() {
        let mut agent = Agent::choosing_offering(listing_offered());
        agent.small_lines();
        agent.list(9, None);
        let id = agent.last("session/list")["id"].as_u64().unwrap();
        let out = agent.feed(&long_answer(id));
        let said = format!("the agent's answer to the list {}", long_cause(id));
        assert_eq!(out.listed, Some(ListAnswer { req: 9, result: Err(said) }));
        agent.list(10, None);
        let id = agent.last("session/list")["id"].as_u64().unwrap();
        let out = agent.feed(&bad_answer(id));
        let said = "the agent's answer to the list isn't one Brindle can read".to_owned();
        assert_eq!(out.listed, Some(ListAnswer { req: 10, result: Err(said) }));
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn a_login_a_list_needs_returns_to_choosing_once_done() {
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        agent.step(Input::Spawned);
        agent.feed(&initialized_with_methods(1, listing_offered()));
        agent.list(9, None);
        let id = agent.last("session/list")["id"].as_u64().unwrap();
        let out = agent.feed(&error(id, AUTH_REQUIRED, "log in first"));
        assert_eq!(
            out.listed,
            Some(ListAnswer {
                req: 9,
                result: Err(Refused::LoginRequired.to_string())
            })
        );
        assert_eq!(*agent.agent_state(), login_required("log in first"));
        agent.login("oauth-personal");
        let id = agent.authenticate_id();
        agent.feed(&result(id, json!({})));
        assert!(matches!(agent.s.phase(), Phase::Choosing { .. }));
        assert_eq!(*agent.agent_state(), AgentState::Choosing { message: None });
        // A ready agent's list keeps its conversation.
        let mut ready = Agent::ready_with_methods();
        ready.s.lists = true;
        ready.list(3, None);
        let id = ready.last("session/list")["id"].as_u64().unwrap();
        ready.feed(&error(id, AUTH_REQUIRED, "log in first"));
        assert_eq!(*ready.s.phase(), Phase::Ready { session: "s1".into() });
    }

    #[test]
    fn a_list_out_when_the_agent_ends_is_answered_with_why() {
        let mut agent = Agent::choosing_offering(listing_offered());
        agent.list(9, None);
        let out = agent.exit();
        assert_eq!(
            out.listed,
            Some(ListAnswer {
                req: 9,
                result: Err(Refused::Exited.to_string())
            })
        );
        assert!(agent.s.rpc.listing().is_none());
    }

    #[test]
    fn a_page_is_bounded_and_keeps_the_agents_order_and_cursor() {
        let rows = (0..MAX_LISTED + 10)
            .map(|n| Listed {
                id: format!("s{n}"),
                cwd: "/w".into(),
                title: Some(format!("t{n}")),
                ..Listed::default()
            })
            .chain([Listed {
                id: "x".repeat(MAX_LISTED_ID + 1),
                cwd: "/w".into(),
                ..Listed::default()
            }])
            .map(ListedRow::Read)
            .collect();
        let listing = Listing {
            rows,
            next: Some("more".into()),
        };
        let first = ListCursor::default();
        let page = page(listing, &first, "/w", PathStyle::Posix);
        assert_eq!(page.conversations.len(), MAX_LISTED);
        assert_eq!(page.conversations[0].id, "s0");
        assert_eq!(page.conversations[MAX_LISTED - 1].id, format!("s{}", MAX_LISTED - 1));
        // Rows remain, so the next page reads on from them.
        assert_eq!(page.next, Some(ListCursor { agent: None, skip: MAX_LISTED as u32 }));
        let long_cursor = Listing {
            next: Some("c".repeat(MAX_CURSOR + 1)),
            ..Listing::default()
        };
        assert_eq!(super::page(long_cursor, &first, "/w", PathStyle::Posix).next, None);
        let long_title = Listing {
            rows: vec![ListedRow::Read(Listed {
                id: "a".into(),
                cwd: "/".into(),
                title: Some("t".repeat(MAX_SESSION_TITLE * 2)),
                ..Listed::default()
            })],
            ..Listing::default()
        };
        let title = super::page(long_title, &first, "/", PathStyle::Posix).conversations[0].title.clone().unwrap();
        assert_eq!(title.chars().count(), MAX_SESSION_TITLE);
        assert!(title.ends_with('…'));
    }

    // --- the index (agents-air-session-management, decision 8) -----------

    fn list_archived(agent: &mut Agent, req: RequestId, archived: bool) -> Output {
        agent.cmd(Command::List { req, cursor: None, archived })
    }

    #[test]
    fn an_index_list_names_its_scope_and_its_rows_facts_come_back() {
        let mut agent = Agent::managing();
        assert_eq!(list_archived(&mut agent, 9, true).reply, Some(Ok(())));
        let list = agent.last("session/list").clone();
        assert_eq!(list["params"]["_meta"]["jetbrains"]["air"]["list"]["archived"], "archived");
        let out = agent.feed(&result(
            list["id"].as_u64().unwrap(),
            json!({"sessions": [
                {"sessionId": "a", "cwd": "/home/u/src", "_meta": {"jetbrains": {"air": {"version": 1,
                    "archived": true, "state": "requires_action", "lastPromptAt": "2026-12-11T23:58:01Z"}}}},
                {"sessionId": "b", "cwd": "/home/u/src", "_meta": {"jetbrains": {"air": {"version": 1,
                    "lastPromptAt": "x".repeat(MAX_LISTED_TIME + 1)}}}}
            ], "nextCursor": null}),
        ));
        let page = listed_ok(&out);
        assert!(page.index);
        assert_eq!(page.next, None, "`null` is no next page");
        assert_eq!(
            page.conversations,
            [
                ListedConversation {
                    id: "a".into(),
                    archived: true,
                    state: Some(brindle_remote_protocol::client::RowState::NeedsInput),
                    prompted: Some("2026-12-11T23:58:01Z".into()),
                    ..ListedConversation::default()
                },
                ListedConversation { id: "b".into(), ..ListedConversation::default() },
            ]
        );
        // The other scope says so too.
        list_archived(&mut agent, 10, false);
        assert_eq!(agent.last("session/list")["params"]["_meta"]["jetbrains"]["air"]["list"]["archived"], "unarchived");
    }

    #[test]
    fn an_archived_list_without_the_index_is_refused_and_a_plain_list_names_no_scope() {
        let mut agent = Agent::ready_offering(listing_offered());
        assert_eq!(list_archived(&mut agent, 9, true).reply, Some(Err(Refused::ArchivedNotOffered)));
        assert_eq!(list_archived(&mut agent, 10, false).reply, Some(Ok(())));
        let list = agent.last("session/list").clone();
        assert_eq!(list["params"].get("_meta"), None);
        let out = agent.feed(&result(list["id"].as_u64().unwrap(), json!({"sessions": []})));
        assert!(!listed_ok(&out).index);
    }

    #[test]
    fn a_cursor_of_16_kib_is_taken_and_passed_on() {
        assert_eq!(MAX_CURSOR, 16 * 1024);
        let mut agent = Agent::managing();
        let cursor = "c".repeat(MAX_CURSOR);
        let wrapped = ListCursor { agent: Some(cursor.clone()), skip: u32::MAX }.encode();
        assert!(wrapped.len() <= MAX_LIST_CURSOR);
        let out = agent.cmd(Command::List { req: 9, cursor: Some(wrapped), archived: false });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(agent.last("session/list")["params"]["cursor"], cursor.as_str());
        let longer = format!("b1:0:{}", "c".repeat(MAX_CURSOR + 1));
        let mut agent = Agent::managing();
        let out = agent.cmd(Command::List { req: 9, cursor: Some(longer), archived: false });
        assert_eq!(out.reply, Some(Err(Refused::BadCursor)), "within the bound, but no reply gives it");
    }

    // --- a long page read on (agents-bounds-no-silent-loss, decision 10) --

    #[test]
    fn a_list_cursor_parses_back_and_one_no_reply_gave_is_refused() {
        for cursor in [
            ListCursor::default(),
            ListCursor { agent: None, skip: 256 },
            ListCursor { agent: Some("p:2".into()), skip: 0 },
            ListCursor { agent: Some("c".repeat(MAX_CURSOR)), skip: u32::MAX },
        ] {
            assert_eq!(ListCursor::parse(&cursor.encode()), Ok(cursor.clone()), "{cursor:?}");
        }
        assert_eq!(ListCursor::default().encode(), "b1:0:");
        for bad in ["", "p1", "b2:0:p1", "b1:", "b1:p1", "b1::p1", "b1:x:p1", "b1:+1:p1", "b1:4294967296:p1"] {
            assert_eq!(ListCursor::parse(bad), Err(Refused::BadCursor), "{bad:?}");
        }
        let long = format!("b1:0:{}", "c".repeat(MAX_LIST_CURSOR));
        assert_eq!(
            ListCursor::parse(&long),
            Err(Refused::TooLongToList { what: "cursor", len: long.len() })
        );
    }

    /// `types R11`: however it is built, a cursor encodes to one that parses
    /// back to it; an empty or over-long agent cursor is none.
    #[test]
    fn every_cursor_built_encodes_to_one_that_parses_back() {
        for (agent, skip) in [
            (None, 0),
            (Some(String::new()), 3),
            (Some("p2".to_owned()), 0),
            (Some("c".repeat(MAX_CURSOR)), u32::MAX),
            (Some("c".repeat(MAX_CURSOR + 1)), 7),
        ] {
            let cursor = ListCursor::new(agent, skip);
            assert_eq!(ListCursor::parse(&cursor.encode()), Ok(cursor.clone()), "{cursor:?}");
        }
        assert_eq!(ListCursor::new(Some(String::new()), 3), ListCursor::new(None, 3));
        assert_eq!(ListCursor::new(Some("c".repeat(MAX_CURSOR + 1)), 7), ListCursor::new(None, 7));
    }

    /// A client's cursor is bytes from outside the process (`railway R5`):
    /// mutated encodings never panic, and what parses encodes back the same.
    #[test]
    fn mutated_list_cursors_never_panic_and_what_parses_round_trips() {
        let mut state: u64 = 0x115f_c0de_0010;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n.max(1) as u64) as usize
        };
        let alphabet = b"b1:0123456789x\xc3\xa9 +-";
        for round in 0..5000 {
            let seed = ListCursor { agent: (round % 3 != 0).then(|| format!("p{round}")), skip: round };
            let mut bytes = seed.encode().into_bytes();
            for _ in 0..1 + below(4) {
                let at = below(bytes.len() + 1);
                match below(3) {
                    0 if at < bytes.len() => {
                        bytes.remove(at);
                    }
                    1 if at < bytes.len() => bytes[at] = alphabet[below(alphabet.len())],
                    _ => bytes.insert(at, alphabet[below(alphabet.len())]),
                }
            }
            let text = String::from_utf8_lossy(&bytes);
            if let Ok(cursor) = ListCursor::parse(&text) {
                assert_eq!(ListCursor::parse(&cursor.encode()), Ok(cursor.clone()), "{text:?}");
            }
        }
    }

    /// `rows` conversations `r0`… in `/home/u/src`, answering a list.
    fn rows_answer(rows: usize, next: Option<&str>) -> Value {
        let sessions: Vec<Value> =
            (0..rows).map(|n| json!({"sessionId": format!("r{n}"), "cwd": "/home/u/src"})).collect();
        json!({"sessions": sessions, "nextCursor": next})
    }

    /// Lists with `cursor`, answers with `answer`, and gives the page and
    /// the cursor the agent was asked with.
    fn list_once(agent: &mut Agent, req: RequestId, cursor: Option<&str>, answer: Value) -> (Page, Value) {
        assert_eq!(agent.list(req, cursor).reply, Some(Ok(())));
        let list = agent.last("session/list").clone();
        let out = agent.feed(&result(list["id"].as_u64().unwrap(), answer));
        (listed_ok(&out).clone(), list["params"]["cursor"].clone())
    }

    fn ids(page: &Page) -> Vec<String> {
        page.conversations.iter().map(|listed| listed.id.clone()).collect()
    }

    #[test]
    fn a_long_page_with_a_cursor_gives_256_then_the_rest_then_the_agents_next_page() {
        let mut agent = Agent::ready_offering(listing_offered());
        let (first, asked) = list_once(&mut agent, 1, None, rows_answer(400, Some("p2")));
        assert_eq!(asked, Value::Null);
        assert_eq!(first.conversations.len(), MAX_LISTED);
        assert_eq!(first.next, Some(ListCursor { agent: None, skip: 256 }));
        let next = first.next.as_ref().map(ListCursor::encode);
        let (second, asked) = list_once(&mut agent, 2, next.as_deref(), rows_answer(400, Some("p2")));
        assert_eq!(asked, Value::Null, "the same page asked for again");
        let want: Vec<String> = (256..400).map(|n| format!("r{n}")).collect();
        assert_eq!(ids(&second), want);
        assert_eq!(second.next, Some(ListCursor { agent: Some("p2".into()), skip: 0 }));
        let next = second.next.as_ref().map(ListCursor::encode);
        let (_, asked) = list_once(&mut agent, 3, next.as_deref(), rows_answer(1, None));
        assert_eq!(asked, "p2", "the agent's next page asked with its cursor");
    }

    #[test]
    fn a_long_page_without_a_cursor_gives_256_then_the_rest_and_no_next() {
        let mut agent = Agent::ready_offering(listing_offered());
        let (first, _) = list_once(&mut agent, 1, None, rows_answer(400, None));
        assert_eq!(first.conversations.len(), MAX_LISTED);
        let next = first.next.as_ref().map(ListCursor::encode);
        assert_eq!(next.as_deref(), Some("b1:256:"));
        let (second, _) = list_once(&mut agent, 2, next.as_deref(), rows_answer(400, None));
        assert_eq!(second.conversations.len(), 144);
        assert_eq!(second.next, None);
    }

    #[test]
    fn rows_of_another_directory_and_unreadable_ones_count_toward_skip() {
        // 10 of another directory, 2 unreadable, 1 with a bad id, then 300.
        let mut sessions: Vec<Value> =
            (0..10).map(|n| json!({"sessionId": format!("o{n}"), "cwd": "/elsewhere"})).collect();
        sessions.extend([json!({"cwd": "/home/u/src"}), json!("not a row"), json!({"sessionId": "", "cwd": "/home/u/src"})]);
        sessions.extend((0..300).map(|n| json!({"sessionId": format!("r{n}"), "cwd": "/home/u/src"})));
        let answer = json!({"sessions": sessions});
        let mut agent = Agent::ready_offering(listing_offered());
        let (first, _) = list_once(&mut agent, 1, None, answer.clone());
        assert_eq!(first.conversations.len(), MAX_LISTED);
        assert_eq!(first.unreadable, 3);
        assert_eq!(first.next, Some(ListCursor { agent: None, skip: 13 + 256 }));
        let next = first.next.as_ref().map(ListCursor::encode);
        let (second, _) = list_once(&mut agent, 2, next.as_deref(), answer);
        let want: Vec<String> = (256..300).map(|n| format!("r{n}")).collect();
        assert_eq!(ids(&second), want);
        assert_eq!(second.unreadable, 0, "rows before skip aren't counted again");
        assert_eq!(second.next, None);
    }
}
