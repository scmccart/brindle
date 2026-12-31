//! The port every session kind implements for the server client's reader
//! and session threads.

use brindle_remote_protocol::RequestId;

use super::agent::{AttachmentChunk, ConversationPage, ForkedConversation, FoundFiles, ReplyError};

/// Where a session delivers its program's output, replays, exits, failures
/// and agent answers.
///
/// Called on the connection's reader thread (`Connection::deliver`),
/// under `catch_unwind`: a panic detaches that session alone and leaves
/// the rest of the connection's running.
pub trait SessionSink: Send {
    /// Output from the program, or from a replay.
    fn output(&mut self, bytes: &[u8]);
    /// A failure that belongs to this tab but doesn't end the session: one
    /// dim line after what the terminal shows (`tab_note`). It is held back
    /// while a replay is, and a repeat is shown once until the session
    /// prints again.
    fn note(&mut self, text: &str);
    /// The session's program got the endpoint's SSH environment because the
    /// login shell's wasn't read: told once, before its output. A terminal
    /// shows it as a [`SessionSink::note`]'s dim line; an agent zone keeps
    /// it as an endpoint note above the conversation.
    fn endpoint_note(&mut self, text: &str) {
        self.note(text);
    }
    /// A replay starts (`true`) or ends.
    fn replay(&mut self, active: bool);
    /// The program exited.
    fn exited(&mut self, code: Option<i32>);
    /// The session can't be got back; `reason` says why.
    fn lost(&mut self, reason: &str);
    /// The session never started: no server, or the core refused it.
    fn failed(&mut self, error: &anyhow::Error);
    /// The core reported another foreground program (`PROCESS`); the
    /// session's `Foreground` has it.
    fn foreground(&mut self) {}
    /// The size the core listed a recorded session at, which its replay is
    /// rendered at; told before its `ATTACH` goes out.
    fn replay_size(&mut self, _cols: u16, _rows: u16) {}
    /// An earlier call into this sink panicked, saying `reason`
    /// (`Connection::deliver`), or [`SessionSink::transcript`] refused
    /// what it was given: the session was let go, detached, and the sink
    /// gets nothing more.
    fn broken(&mut self, reason: &str);
    /// An agent session's transcript events (`TRANSCRIPT`, client protocol
    /// 4), each a JSON object, in order; a replay's come between
    /// [`SessionSink::replay`]'s start and end. `Err` says why they couldn't
    /// be followed (an event that doesn't decode or fold): the session is
    /// then let go as broken, as for a panic. A terminal's sink never gets
    /// one from a correct core, and logs and drops it.
    fn transcript(&mut self, events: Vec<serde_json::Value>) -> std::result::Result<(), String> {
        log::debug!("terminal server: {} transcript events for a terminal dropped", events.len());
        Ok(())
    }
    /// The core answered the agent request `request` (`OK`, or `ERROR`
    /// with its text: [`ReplyError::Failed`]), or the request failed with
    /// the link or connection: [`ReplyError::Unanswered`] when it was
    /// written on a link that went down before its answer, so the core may
    /// have taken it. Only an agent session's sink sends requests that come
    /// back here.
    fn reply(&mut self, _request: RequestId, _outcome: std::result::Result<(), ReplyError>) {}
    /// The session's thread handed the tab the running session: requests
    /// can go through it now (OpenSpec change `agents-client-state-fixes`,
    /// decision 2). Called on that thread, after the session's phase says
    /// so, never on the reader. A terminal's sink ignores it.
    fn running(&mut self) {}
    /// One `AGENT_PAGE` frame answering the agent request `request` (an
    /// `AGENT_FETCH`, OpenSpec change `agents-log-paging`): its events, and
    /// on the last frame whether more are earlier. The sink folds the
    /// request's frames in front at the last; `Err` says why they couldn't
    /// be, and the session is let go as broken. Its [`SessionSink::reply`]
    /// follows the last frame. A terminal's sink never gets one.
    fn page(
        &mut self,
        _request: RequestId,
        events: Vec<serde_json::Value>,
        _last: Option<bool>,
    ) -> std::result::Result<(), String> {
        log::debug!("terminal server: a page of {} events for a terminal dropped", events.len());
        Ok(())
    }
    /// A subagent conversation's transcript events (`TRANSCRIPT` with its
    /// `thread`, OpenSpec change `agents-air-background-work`), sent only
    /// while this connection watches it; `Err` as for
    /// [`SessionSink::transcript`]. A terminal's sink never gets one.
    fn thread_transcript(&mut self, thread: u32, events: Vec<serde_json::Value>) -> std::result::Result<(), String> {
        log::debug!("terminal server: {} transcript events of thread {thread} for a terminal dropped", events.len());
        Ok(())
    }
    /// One `AGENT_PAGE` frame of subagent `thread` answering the agent
    /// request `request` (an `AGENT_WATCH`): as [`SessionSink::page`],
    /// the page folded at its last frame, whose reply follows. A
    /// terminal's sink never gets one.
    fn thread_page(
        &mut self,
        _request: RequestId,
        thread: u32,
        events: Vec<serde_json::Value>,
        _last: Option<bool>,
    ) -> std::result::Result<(), String> {
        log::debug!("terminal server: a page of {} events of thread {thread} for a terminal dropped", events.len());
        Ok(())
    }
    /// `AGENT_CONVERSATIONS` answering the agent request `request` (an
    /// `AGENT_LIST`, OpenSpec change `agents-session-list`): a page of the
    /// agent's conversations, and the cursor for the next. A terminal's sink
    /// never gets one.
    fn conversations(&mut self, _request: RequestId, listed: ConversationPage) {
        log::debug!("terminal server: {} listed conversations for terminal dropped", listed.conversations.len());
    }
    /// `AGENT_FORKED` answering the agent request `request` (an
    /// `AGENT_FORK`, OpenSpec change `agents-air-session-management`): the
    /// new conversation, in place of an `OK`. A terminal's sink never gets
    /// one.
    fn forked(&mut self, _request: RequestId, forked: ForkedConversation) {
        log::debug!("terminal server: fork {} for terminal dropped", forked.id);
    }
    /// `ATTACHMENT` answering the agent request `request` (an
    /// `AGENT_READ_ATTACHMENT`, OpenSpec changes `agents-prompt-context`
    /// and `agents-prompt-images`): a piece of a kept attachment. A
    /// terminal's sink never gets one.
    fn attachment(&mut self, _request: RequestId, piece: AttachmentChunk) {
        log::debug!("terminal server: attachment {} for terminal dropped", piece.id);
    }
    /// The writer took `sent` bytes of upload `request`'s pieces (OpenSpec
    /// change `agents-prompt-images`, decision 6). A terminal's sink never
    /// gets one.
    fn upload_progress(&mut self, _request: RequestId, _sent: u64) {}

    /// `GIT`: directory `dir`'s git state (OpenSpec change
    /// `agents-git-status`), for a zone whose `GIT_STATUS` named `dir`;
    /// `request` is that ask's id when this read answers it, `None` when
    /// the core pushed it after an agent's tool call or turn ended. A
    /// terminal's sink never gets one.
    fn git(&mut self, _request: Option<RequestId>, dir: &str, _state: brindle_remote_protocol::client::GitState) {
        log::debug!("terminal server: git state of {dir} for terminal dropped");
    }
    /// `AGENT_FILES` answering the agent request `request` (an
    /// `AGENT_FIND_FILES`, OpenSpec change `agents-file-mentions`): the
    /// files in the session's directory that match a query, best first. A
    /// terminal's sink never gets one.
    fn files(&mut self, _request: RequestId, found: FoundFiles) {
        log::debug!("terminal server: {} files found for terminal dropped", found.paths.len());
    }
    /// `AGENT_RULE_TRIED` answering the agent request `request` (an
    /// `AGENT_RULE_TRY`, OpenSpec change `agents-permission-rules`), with only
    /// the suggestions whose kind this build knows. A terminal's sink never
    /// gets one.
    fn rule_tried(&mut self, _request: RequestId, _tried: brindle_remote_protocol::client::RuleTried) {
        log::debug!("terminal server: a tried rule for terminal dropped");
    }
    /// The link to the core went down; the session stays shown, and a
    /// reconnect's replay of it (or its loss) follows.
    fn link_down(&mut self) {}
}
