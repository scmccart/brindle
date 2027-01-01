//! Brindle's one door to `brindle-transcript`: the types an agent zone
//! folds and shows, re-exported, and the two mappings from an agent's
//! activity onto program status's states. No other file in `src/` names
//! the crate (`tests/architecture.rs` checks it), so its name and paths
//! change in one place.
//!
//! Pure: values in, values out.

pub use brindle_transcript::{
    Activity, AgentState, Asked, AskedCommand, AskedRun, Attachment, Citation, ContextUsage, Conversation, Cost, IMAGE_HEAD, IMAGE_LIMIT, ImageType, MAX_ATTACHMENTS,
    PROMPT_IMAGES, UPLOAD_LIMIT, DiffLine, Entry, EntryId, Event, Exit, FileChange, FileOp, HoldReason, image_type,
    LoginKind, LoginMethod, NoticeLevel, NoticeWeight, OptionCategory, OptionChoice, OptionControl, Output, PAGE_BYTES, PermissionKind,
    PermissionOption, PermissionOutcome, SendingHow, SessionOption, Slot, SlashCommand, StopReason, ToolItem, ToolKind, ToolStatus,
    StartStage, Transcript, TurnState, Window, clean, cleaned_len, image_size,
};
/// The longest prompt text the server takes (OpenSpec change
/// `agents-prompt-paste-attachment`): what a launch's first prompt is
/// measured by.
pub use brindle_transcript::MAX_PROMPT;
/// The size an agent's text arrives in, for the tests that cut a message there.
#[cfg(test)]
pub use brindle_transcript::TEXT_CHUNK;
pub use brindle_transcript::SessionDetails;
/// How a conversation's cost was paid for, and its total as its host's
/// ledger counts it (OpenSpec change `agents-billing-plan`).
pub use brindle_transcript::{Billing, SpentCost};
/// The agent's quota and a turn refused at a limit (OpenSpec change
/// `agents-quota-status`).
pub use brindle_transcript::{
    Amounts as QuotaAmounts, LimitHit, MeterStatus, Nano, PoolState, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource,
    Share as QuotaShare, Unit as QuotaUnit, WindowLength,
};
/// The agent's plans (OpenSpec change `agents-plans`).
pub use brindle_transcript::{ItemStatus, Plan, PlanBody, Priority};
/// AIR's failure records, compactions, tool hints and mode kinds (OpenSpec
/// change `agents-air-extensions`).
pub use brindle_transcript::{
    CompactionFacts, CompactionStatus, CompactionTrigger, FailureAction, FailureCategory, ModeKind, Severity, ToolHint,
};
/// Codex's message phases and the option a command sets (OpenSpec change
/// `agents-air-codex`).
pub use brindle_transcript::{MessagePhase, SetsOption};
/// A question, its form, its outcome and the answer check both sides share,
/// and the agent's own turn (OpenSpec change `agents-form-elicitation`).
pub use brindle_transcript::{AgentTurn, Field, FieldKind, Form, QuestionOutcome, TextFormat, form};
/// Remote Control's state, its link, and whether an agent offers it
/// (OpenSpec change `agents-remote-control`).
pub use brindle_transcript::{RemoteControl, RemoteLink, offers_remote_control};
/// The user's permission rules in a session: their state, the one that
/// answered a request, and why no rule may answer one (OpenSpec change
/// `agents-permission-rules`).
pub use brindle_transcript::{ByHand, RuleDecision, RuleList, RuleRef, RuledBy, RulesState};
/// The rules that allowed a joined command's parts, which only tests make here.
#[cfg(test)]
pub use brindle_transcript::AllowedParts;
/// What a user message's point allows (OpenSpec change
/// `agents-air-session-management`, decision 3).
pub use brindle_transcript::PointUse;
/// The work an agent session does beside its main conversation: subagent
/// conversations, background tasks and the goal (OpenSpec change
/// `agents-air-background-work`).
pub use brindle_transcript::{
    Ask, BackgroundTask, Child, ChildEnd, ChildState, Goal, GoalAction, GoalStatus, TaskKind, TaskState, ThreadId,
};
/// Files an agent sent (OpenSpec change `agents-mcp-server`, decision 9),
/// and the server's copies of them (`agents-sent-files`, decision 1).
pub use brindle_transcript::{
    MAX_PICTURE_PIXELS, MAX_SENT_BYTES, NotKept, NotShown, Original, Picture, SentCopy, SentFile, SentFiles, SentId, SentState, StoreName,
};
/// What the zone's tests build them with.
#[cfg(test)]
pub use brindle_transcript::SentPath;
/// The tests' points; the app reads them inside an [`Entry`].
#[cfg(test)]
pub use brindle_transcript::Point;
/// What the tests page lists with (OpenSpec change
/// `agents-bounds-no-silent-loss`); the app folds pages through
/// [`Transcript`].
#[cfg(test)]
pub use brindle_transcript::{ListPage, command_pages};
/// What the zone's tests build forms with; the app reads them inside a
/// [`Form`].
#[cfg(test)]
pub use brindle_transcript::{Choice, FormValue, OtherAnswer};
/// What the zone's tests build AIR's records with; the app reads them
/// inside an [`Entry`] or a [`SessionOption`].
#[cfg(test)]
pub use brindle_transcript::{Failure, SkillMark};
/// A plan's item, which the tests build; the app reads them inside a
/// [`Plan`].
#[cfg(test)]
pub use brindle_transcript::PlanItem;
/// A kept text's id: a shown attachment's highlight is named by it
/// (`agents-code-highlighting`).
pub use brindle_transcript::AttachmentId;
/// The tests' resolved defaults; the app reads them inside a
/// [`SessionOption`].
#[cfg(test)]
pub use brindle_transcript::OptionDefault;

/// A diff's hunks, which a highlight reads the two sides of
/// (`agents-code-highlighting`).
pub use brindle_transcript::Hunk;
/// What the zone's tests build tool content with.
#[cfg(test)]
pub use brindle_transcript::{AskedDir, ITEM_LIMIT};
/// A file a call works on: a request's names its rule.
pub use brindle_transcript::Location;
/// Which characters a permission request writes out.
pub use brindle_transcript::draws_blank;
/// The most locations the log keeps of a call.
pub use brindle_transcript::MAX_LOCATIONS;
/// The bound the server cuts a raw input at, for the tests.
#[cfg(test)]
pub use brindle_transcript::RAW_LIMIT;

/// What the zone's tests build conversations with; the zone itself reads
/// only whether one is continuable.
#[cfg(test)]
pub use brindle_transcript::Continuation;

use brindle_term_core::status::State;
use brindle_remote_protocol::client::AgentActivity;

/// The status a live agent zone shows for what its transcript says the
/// agent is doing: one to one, in program status's names.
pub fn status_of(activity: Activity) -> State {
    match activity {
        Activity::Idle => State::Idle,
        Activity::Working => State::Working,
        Activity::Blocked => State::Blocked,
        Activity::Done => State::Done,
        Activity::Error => State::Error,
    }
}

/// The status a listed agent session shows (the sessions palette, the
/// sweep) for the activity its listing gives: one to one, as
/// [`status_of`].
pub fn listed_status(activity: AgentActivity) -> State {
    match activity {
        AgentActivity::Idle => State::Idle,
        AgentActivity::Working => State::Working,
        AgentActivity::Blocked => State::Blocked,
        AgentActivity::Done => State::Done,
        AgentActivity::Error => State::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_activity_maps_onto_its_state() {
        let table = [
            (Activity::Idle, State::Idle),
            (Activity::Working, State::Working),
            (Activity::Blocked, State::Blocked),
            (Activity::Done, State::Done),
            (Activity::Error, State::Error),
        ];
        for (activity, state) in table {
            assert_eq!(status_of(activity), state, "{activity:?}");
        }
    }

    #[test]
    fn a_listed_activity_maps_onto_its_state() {
        let table = [
            (AgentActivity::Idle, State::Idle),
            (AgentActivity::Working, State::Working),
            (AgentActivity::Blocked, State::Blocked),
            (AgentActivity::Done, State::Done),
            (AgentActivity::Error, State::Error),
        ];
        for (activity, state) in table {
            assert_eq!(listed_status(activity), state, "{activity:?}");
        }
    }

    /// Both mappings agree: a session shows the same status listed as live.
    #[test]
    fn listed_and_live_agree() {
        let pairs = [
            (Activity::Idle, AgentActivity::Idle),
            (Activity::Working, AgentActivity::Working),
            (Activity::Blocked, AgentActivity::Blocked),
            (Activity::Done, AgentActivity::Done),
            (Activity::Error, AgentActivity::Error),
        ];
        for (live, listed) in pairs {
            assert_eq!(status_of(live), listed_status(listed), "{live:?}");
        }
    }
}
