//! Transcript tests that pin client protocols 1–4, the relay link and H1 on
//! the wire.
//!
//! Each fixture in `tests/fixtures/` is one connection's frames in order, as
//! hex text: `<sender> <type> <length> <payload>` per frame, with a comment
//! above it naming the message and showing a JSON payload as text. Comments
//! and blank lines are ignored when decoding.
//!
//! - `fixtures_decode_to_the_expected_messages` decodes every fixture and
//!   compares it with the messages below.
//! - `encoding_the_messages_reproduces_the_fixtures` encodes the messages
//!   and compares the result with each fixture, byte for byte.
//! - `every_message_variant_and_form_appears_in_a_transcript` checks that
//!   every variant of the five message enums, and the nested forms named in
//!   [`expected_forms`], is in some transcript.
//! - `every_meta_in_the_fixtures_is_read_whole` reads every session meta
//!   the fixtures carry, none of which may be refused.
//!
//! A change to any message's encoding fails the first two. A fixture that
//! has shipped is frozen (process R5): a new message, field or form gets a
//! new transcript, and the old fixtures keep passing byte for byte.
//! `BRINDLE_REGEN_FIXTURES=1 cargo test -p brindle-remote-protocol --test
//! transcripts` writes only fixtures that don't exist yet; it never rewrites
//! one. To rework a fixture that never shipped, delete it and regenerate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::Once;

use brindle_remote_protocol::Frame;
use brindle_remote_protocol::client::{self, KillTarget, Policy, VersionRange};
use brindle_remote_protocol::holder::{self, Previous};
use brindle_remote_protocol::relay;
use brindle_remote_protocol::tools;
use serde_json::{Value, json};

/// Declares an enum's forms: a function naming the form of a value, from a
/// match over every variant with no `_ =>` arm (railway R3), and the list
/// of every name. A new variant fails to compile here until it is named,
/// and once named it must appear in a transcript.
macro_rules! forms {
    ($name:ident, $all:ident, $ty:ty, $prefix:literal: $($variant:ident),+ $(,)?) => {
        fn $name(value: &$ty) -> &'static str {
            type Enum = $ty;
            match value {
                $(Enum::$variant { .. } => concat!($prefix, stringify!($variant)),)+
            }
        }
        const $all: &[&str] = &[$(concat!($prefix, stringify!($variant))),+];
    };
}

forms!(to_core_form, TO_CORE_FORMS, client::ToCore, "client::ToCore::":
    Hello, Spawn, Data, Resize, Close, Attach, Detach, List, Kill, Status, Stop, StepDown,
    Reparent, SetLayout, SpawnAgent, AgentPrompt, AgentCancel, AgentPermission, AgentUnqueue,
    AgentResend, AgentSendNow, AgentRemote, AgentRules, AgentRulesPause, AgentRuleTry, AgentRestart, AgentLogin, AgentFetch, AgentList, AgentChoose, AgentSetOption,
    AgentReadAttachment, AgentUploadBegin, AgentUploadChunk, AgentUploadEnd, AgentFindFiles,
    AgentSetTitle, AgentDismissPlan, FindDirs, AgentRetry, AgentClear, AgentReply, Usage,
    AgentRewind, AgentFork, AgentArchive, AgentRename, AgentWatch, AgentStopTask, AgentGoal, QuotaRead,
    GitStatus);
forms!(git_state_form, GIT_STATE_FORMS, client::GitState, "client::GitState::":
    Repo, NotARepo, NoGit, Refused, TimedOut);
forms!(head_form, HEAD_FORMS, client::Head, "client::Head::": Branch, Detached, Unborn);
forms!(goal_action_form, GOAL_ACTION_FORMS, client::GoalAction, "client::GoalAction::":
    Pause, Resume, Clear);
forms!(row_state_form, ROW_STATE_FORMS, client::RowState, "client::RowState::":
    Running, Idle, NeedsInput, Reviewing, Failed);
forms!(reply_form, REPLY_FORMS, client::Reply, "client::Reply::": Submit, Skip);
forms!(suggestions_form, SUGGESTIONS_FORMS, client::Suggestions, "client::Suggestions::": On, Off);
forms!(billing_form, BILLING_FORMS, client::BillingSetting, "client::BillingSetting::": Auto, Subscription, Api);
forms!(usage_billing_form, USAGE_BILLING_FORMS, client::UsageBilling, "client::UsageBilling::":
    Billed, Subscription, Unknown);
forms!(option_value_form, OPTION_VALUE_FORMS, client::OptionValue, "client::OptionValue::":
    Choice, Toggle);
forms!(prompt_attachment_form, PROMPT_ATTACHMENT_FORMS, client::PromptAttachment,
    "client::PromptAttachment::": Link, Upload);
forms!(upload_kind_form, UPLOAD_KIND_FORMS, client::UploadKind, "client::UploadKind::":
    Text, Png, Jpeg, Gif, Webp);
forms!(kept_store_form, KEPT_STORE_FORMS, client::KeptStore, "client::KeptStore::": Attachments, Sent);
forms!(to_client_form, TO_CLIENT_FORMS, client::ToClient, "client::ToClient::":
    Welcome, Error, Spawned, Data, Exit, ReplayStart, ReplayEnd, Sessions, ServerStatus, Ok,
    Process, Transcript, AgentPage, AgentConversations, Attachment, AgentFiles, Dirs, UsageLedger,
    AgentForked, Quota, Git, AgentUploadGot, AgentRuleTried);
forms!(to_holder_form, TO_HOLDER_FORMS, holder::ToHolder, "holder::ToHolder::":
    Hello, Spawn, Input, Resize, Hangup, CheckpointBegin, CheckpointChunk, CheckpointEnd, Drain,
    Goodbye, Reparent, Pause, Resume, SetMeta, SpawnPipes, CheckpointAppend, SpawnRecord);
forms!(holder_to_core_form, HOLDER_TO_CORE_FORMS, holder::ToCore, "holder::ToCore::":
    Welcome, Output, Spawned, SpawnFailed, Exited, Error, CheckpointBegin, CheckpointChunk,
    CheckpointEnd, TailBegin, TailChunk, TailEnd, StderrTail);
forms!(activity_form, ACTIVITY_FORMS, client::AgentActivity, "client::AgentActivity::":
    Idle, Working, Blocked, Done, Error);
forms!(spawn_mode_form, SPAWN_MODE_FORMS, holder::SpawnMode, "holder::SpawnMode::": Pty, Pipes, Record);
forms!(share_form, SHARE_FORMS, holder::Share, "holder::Share::": Process, Member);

/// Whether a permission answer chose an option or answered it cancelled.
fn permission_option_form(answer: &client::AgentPermission) -> &'static str {
    match answer.option {
        Some(_) => "client::AgentPermission.option=Some",
        None => "client::AgentPermission.option=None",
    }
}
/// Whether a `WELCOME` offers file searches (`agents-file-mentions`).
fn find_files_form(welcome: &client::Welcome) -> &'static str {
    match welcome.find_files {
        true => "client::Welcome.find_files=true",
        false => "client::Welcome.find_files=false",
    }
}
const FIND_FILES_FORMS: &[&str] = &["client::Welcome.find_files=true", "client::Welcome.find_files=false"];

/// Whether a `WELCOME` offers directory lookups (`agents-directory-picker`).
fn find_dirs_form(welcome: &client::Welcome) -> &'static str {
    match welcome.find_dirs {
        true => "client::Welcome.find_dirs=true",
        false => "client::Welcome.find_dirs=false",
    }
}
const FIND_DIRS_FORMS: &[&str] = &["client::Welcome.find_dirs=true", "client::Welcome.find_dirs=false"];

/// Whether a `WELCOME` takes clears (`agents-clear-rename`).
fn clear_form(welcome: &client::Welcome) -> &'static str {
    match welcome.clear {
        true => "client::Welcome.clear=true",
        false => "client::Welcome.clear=false",
    }
}
const CLEAR_FORMS: &[&str] = &["client::Welcome.clear=true", "client::Welcome.clear=false"];

/// Whether a `WELCOME` keeps a usage ledger (`agents-usage-ledger`).
fn usage_form(welcome: &client::Welcome) -> &'static str {
    match welcome.usage {
        true => "client::Welcome.usage=true",
        false => "client::Welcome.usage=false",
    }
}
const USAGE_FORMS: &[&str] = &["client::Welcome.usage=true", "client::Welcome.usage=false"];

/// Whether a `WELCOME` takes `QUOTA_READ` (`agents-quota-status`).
fn quota_form(welcome: &client::Welcome) -> &'static str {
    match welcome.quota {
        true => "client::Welcome.quota=true",
        false => "client::Welcome.quota=false",
    }
}
const QUOTA_FORMS: &[&str] = &["client::Welcome.quota=true", "client::Welcome.quota=false"];

/// Whether a `WELCOME` reads git state (`agents-git-status`).
fn git_form(welcome: &client::Welcome) -> &'static str {
    match welcome.git {
        true => "client::Welcome.git=true",
        false => "client::Welcome.git=false",
    }
}
const GIT_FORMS: &[&str] = &["client::Welcome.git=true", "client::Welcome.git=false"];

/// Whether a `WELCOME` says the core's home directory
/// (`agents-remote-home-paths`).
fn home_form(welcome: &client::Welcome) -> &'static str {
    match welcome.home {
        Some(_) => "client::Welcome.home=Some",
        None => "client::Welcome.home=None",
    }
}
const HOME_FORMS: &[&str] = &["client::Welcome.home=Some", "client::Welcome.home=None"];

/// Whether a `WELCOME` takes `AGENT_SEND_NOW`
/// (`agents-prompt-ghost-text-send-now`).
fn send_now_form(welcome: &client::Welcome) -> &'static str {
    match welcome.send_now {
        true => "client::Welcome.send_now=true",
        false => "client::Welcome.send_now=false",
    }
}
const SEND_NOW_FORMS: &[&str] = &["client::Welcome.send_now=true", "client::Welcome.send_now=false"];

/// Whether a `WELCOME` takes `AGENT_REMOTE`, and which way one asks
/// (`agents-remote-control`).
fn remote_form(welcome: &client::Welcome) -> &'static str {
    match welcome.remote {
        true => "client::Welcome.remote=true",
        false => "client::Welcome.remote=false",
    }
}
fn remote_on_form(remote: &client::AgentRemote) -> &'static str {
    match remote.on {
        true => "client::AgentRemote.on=true",
        false => "client::AgentRemote.on=false",
    }
}
const REMOTE_FORMS: &[&str] = &[
    "client::Welcome.remote=true",
    "client::Welcome.remote=false",
    "client::AgentRemote.on=true",
    "client::AgentRemote.on=false",
];

forms!(rule_decision_form, RULE_DECISION_FORMS, client::RuleDecision, "client::RuleDecision::": Allow, Ask, Deny);
forms!(rule_list_form, RULE_LIST_FORMS, client::RuleListForm, "client::RuleListForm::": Ready, Broken);
forms!(kept_rules_form, KEPT_RULES_FORMS, holder::KeptRules, "holder::KeptRules::": Whole, Lost);

forms!(rule_tried_form, RULE_TRIED_FORMS, client::RuleTried, "client::RuleTried::": Waits, Gone, Lost, Refused);
forms!(rule_allows_form, RULE_ALLOWS_FORMS, client::RuleAllows, "client::RuleAllows::":
    ThisCommand, AnyArguments, ShortArguments, Parts, ChangeFiles, ReadFiles, ChangeDirectory, ReadDirectory, ThisTool, ThisUrl, Unknown);

/// Whether an `AGENT_RULE_TRY` has a filter, and what its answer says of it.
fn rule_try_form(ask: &client::AgentRuleTry) -> &'static str {
    match ask.when {
        Some(_) => "client::AgentRuleTry.when=Some",
        None => "client::AgentRuleTry.when=None",
    }
}
fn rule_tried_forms(tried: &client::RuleTried) -> Vec<&'static str> {
    let mut forms = vec![rule_tried_form(tried)];
    if let client::RuleTried::Waits { suggestions, would_allow, command } = tried {
        forms.extend(suggestions.iter().map(|suggestion| rule_allows_form(&suggestion.allows)));
        forms.extend(command.as_ref().map(|_| "client::RuleTried::Waits.command=Some"));
        forms.push(match would_allow {
            Some(_) => "client::RuleTried::Waits.would_allow=Some",
            None => "client::RuleTried::Waits.would_allow=None",
        });
    }
    forms
}
const RULE_TRY_FORMS: &[&str] = &[
    "client::AgentRuleTry.when=Some",
    "client::AgentRuleTry.when=None",
    "client::AgentRuleTry.thread=Some",
    "client::RuleTried::Waits.would_allow=Some",
    "client::RuleTried::Waits.would_allow=None",
    "client::RuleTried::Waits.command=Some",
];

/// The forms `agents-permission-rules` adds: whether a `WELCOME` takes rules,
/// whose rules an `AGENT_RULES` replaces, and which way a pause asks.
fn rules_offer_form(welcome: &client::Welcome) -> &'static str {
    match welcome.rules {
        true => "client::Welcome.rules=true",
        false => "client::Welcome.rules=false",
    }
}
fn rules_session_form(rules: &client::AgentRules) -> &'static str {
    match rules.session {
        Some(_) => "client::AgentRules.session=Some",
        None => "client::AgentRules.session=None",
    }
}
fn rules_paused_form(pause: &client::AgentRulesPause) -> &'static str {
    match pause.paused {
        true => "client::AgentRulesPause.paused=true",
        false => "client::AgentRulesPause.paused=false",
    }
}
fn spawn_rules_form(spawn: &client::SpawnAgent) -> &'static str {
    match spawn.rules {
        Some(_) => "client::SpawnAgent.rules=Some",
        None => "client::SpawnAgent.rules=None",
    }
}
fn rules_forms(rules: &client::RulesForm) -> Vec<&'static str> {
    let lists = [&rules.global, &rules.profile];
    let decisions = lists.into_iter().flat_map(|list| list.rules()).map(|rule| rule_decision_form(&rule.decision));
    lists.into_iter().map(rule_list_form).chain(decisions).collect()
}
const RULES_FORMS: &[&str] = &[
    "client::Welcome.rules=true",
    "client::Welcome.rules=false",
    "client::AgentRules.session=Some",
    "client::AgentRules.session=None",
    "client::AgentRulesPause.paused=true",
    "client::AgentRulesPause.paused=false",
    "client::SpawnAgent.rules=Some",
    "client::SpawnAgent.rules=None",
];

/// The forms `remotes-pace-transfers` adds: whether a `WELCOME` takes paced
/// transfers, an upload asks for acknowledgements, and a read has a length.
fn paced_form(welcome: &client::Welcome) -> &'static str {
    match welcome.paced {
        true => "client::Welcome.paced=true",
        false => "client::Welcome.paced=false",
    }
}
fn acks_form(begin: &client::AgentUploadBegin) -> &'static str {
    match begin.acks {
        true => "client::AgentUploadBegin.acks=true",
        false => "client::AgentUploadBegin.acks=false",
    }
}
fn length_form(read: &client::AgentReadAttachment) -> &'static str {
    match read.length {
        Some(_) => "client::AgentReadAttachment.length=Some",
        None => "client::AgentReadAttachment.length=None",
    }
}
const PACED_FORMS: &[&str] = &[
    "client::Welcome.paced=true",
    "client::Welcome.paced=false",
    "client::AgentUploadBegin.acks=true",
    "client::AgentUploadBegin.acks=false",
    "client::AgentReadAttachment.length=Some",
    "client::AgentReadAttachment.length=None",
];

/// The forms `agents-small-thumbnails` adds: whether a `WELCOME` offers small
/// pictures, a read asks for one, and an `ERROR` says why there is none.
fn small_pictures_form(welcome: &client::Welcome) -> &'static str {
    match welcome.small_pictures {
        true => "client::Welcome.small_pictures=true",
        false => "client::Welcome.small_pictures=false",
    }
}
fn within_form(read: &client::AgentReadAttachment) -> &'static str {
    match read.within {
        Some(_) => "client::AgentReadAttachment.within=Some",
        None => "client::AgentReadAttachment.within=None",
    }
}
fn no_picture_form(error: &client::ErrorMessage) -> &'static str {
    match error.picture {
        Some(client::NoPicture::Undrawable) => "client::ErrorMessage.picture=Undrawable",
        Some(client::NoPicture::Unavailable) => "client::ErrorMessage.picture=Unavailable",
        None => "client::ErrorMessage.picture=None",
    }
}
const SMALL_PICTURE_FORMS: &[&str] = &[
    "client::Welcome.small_pictures=true",
    "client::Welcome.small_pictures=false",
    "client::AgentReadAttachment.within=Some",
    "client::AgentReadAttachment.within=None",
    "client::ErrorMessage.picture=Undrawable",
    "client::ErrorMessage.picture=Unavailable",
    "client::ErrorMessage.picture=None",
];

/// Whether a `GIT_STATUS` names the command its reads run
/// (`agents-git-status`, the `[agent] git_command` key).
fn git_command_form(status: &client::GitStatus) -> &'static str {
    match status.command {
        Some(_) => "client::GitStatus.command=Some",
        None => "client::GitStatus.command=None",
    }
}
const GIT_COMMAND_FORMS: &[&str] = &["client::GitStatus.command=Some", "client::GitStatus.command=None"];

/// Whether a `GIT` answers an ask or is pushed, its state's kind, and a
/// repository's head and optional parts (`agents-git-status`).
fn git_answer_forms(git: &client::Git) -> Vec<&'static str> {
    let mut forms = vec![
        match git.req {
            Some(_) => "client::Git.req=Some",
            None => "client::Git.req=None",
        },
        git_state_form(&git.state),
    ];
    if let client::GitState::Repo(repo) = &git.state {
        forms.push(head_form(&repo.head));
        let every = repo.upstream.is_some()
            && repo.worktree.is_some()
            && repo.top.is_some()
            && repo.prefix.as_ref().is_some_and(|prefix| !prefix.is_empty())
            && repo.untracked.is_some()
            && repo.lines.is_some();
        if every {
            forms.push("client::GitRepo=every");
        }
        if repo.untracked.is_none() && repo.lines.is_none() {
            forms.push("client::GitRepo=partial");
        }
    }
    forms
}
const GIT_ANSWER_FORMS: &[&str] = &[
    "client::Git.req=Some",
    "client::Git.req=None",
    "client::GitRepo=every",
    "client::GitRepo=partial",
];

/// The forms `agents-air-session-management` adds: whether a `WELCOME`
/// takes the four requests, a fork names an entry, an archive archives or
/// unarchives, a list asks for archived conversations, and a reply comes
/// from an agent's index.
fn manage_form(welcome: &client::Welcome) -> &'static str {
    match welcome.manage {
        true => "client::Welcome.manage=true",
        false => "client::Welcome.manage=false",
    }
}
fn fork_entry_form(fork: &client::AgentFork) -> &'static str {
    match fork.entry {
        Some(_) => "client::AgentFork.entry=Some",
        None => "client::AgentFork.entry=None",
    }
}
fn archive_form(archive: &client::AgentArchive) -> &'static str {
    match archive.archived {
        true => "client::AgentArchive.archived=true",
        false => "client::AgentArchive.archived=false",
    }
}
fn list_archived_form(list: &client::AgentList) -> &'static str {
    match list.archived {
        true => "client::AgentList.archived=true",
        false => "client::AgentList.archived=false",
    }
}
fn index_form(conversations: &client::AgentConversations) -> &'static str {
    match conversations.index {
        true => "client::AgentConversations.index=true",
        false => "client::AgentConversations.index=false",
    }
}
const MANAGE_FORMS: &[&str] = &[
    "client::Welcome.manage=true",
    "client::Welcome.manage=false",
    "client::AgentFork.entry=Some",
    "client::AgentFork.entry=None",
    "client::AgentArchive.archived=true",
    "client::AgentArchive.archived=false",
    "client::AgentList.archived=true",
    "client::AgentList.archived=false",
    "client::AgentConversations.index=true",
    "client::AgentConversations.index=false",
];

/// The forms `agents-air-background-work` adds: whether a `WELCOME` takes
/// the three requests and threads, and whether each message that may name
/// a thread does.
fn background_form(welcome: &client::Welcome) -> &'static str {
    match welcome.background {
        true => "client::Welcome.background=true",
        false => "client::Welcome.background=false",
    }
}
fn watch_form(watch: &client::AgentWatch) -> &'static str {
    match watch.thread {
        Some(_) => "client::AgentWatch.thread=Some",
        None => "client::AgentWatch.thread=None",
    }
}
/// `form` when a message names a thread; a main conversation's message is
/// every earlier transcript's, so only the thread is a new form.
fn thread_form(thread: Option<u32>, form: &'static str) -> Option<&'static str> {
    thread.map(|_| form)
}
const BACKGROUND_FORMS: &[&str] = &[
    "client::Welcome.background=true",
    "client::Welcome.background=false",
    "client::AgentWatch.thread=Some",
    "client::AgentWatch.thread=None",
    "client::AgentFetch.thread=Some",
    "client::AgentPermission.thread=Some",
    "client::Transcript.thread=Some",
    "client::AgentPage.thread=Some",
];

/// The forms `agents-bounds-no-silent-loss` adds inside a `TRANSCRIPT`'s
/// events (decision 5): a list's page (`ListPage`) and a select's choices
/// continued on the next page (`MoreChoices`). The events are
/// `brindle-transcript`'s, carried unread, so they are read as JSON.
fn list_page_forms(events: &[serde_json::Value]) -> Vec<&'static str> {
    let mut forms = Vec::new();
    for event in events {
        if event.get("page").is_some() {
            forms.push("transcript::ListPage");
        }
        if event.get("more").is_some() {
            forms.push("transcript::MoreChoices");
        }
    }
    forms
}
const LIST_PAGE_FORMS: &[&str] = &["transcript::ListPage", "transcript::MoreChoices"];

/// Whether a `USAGE` asks since a day or for all time.
fn usage_since_form(usage: &client::Usage) -> &'static str {
    match usage.since {
        Some(_) => "client::Usage.since=Some",
        None => "client::Usage.since=None",
    }
}
const USAGE_SINCE_FORMS: &[&str] = &["client::Usage.since=Some", "client::Usage.since=None"];

/// Whether a `USAGE` ends on a day and lists conversations, and what a
/// `USAGE_LEDGER` answers of both and of the plans
/// (`agents-billing-plan`).
fn usage_span_forms(usage: &client::Usage) -> [&'static str; 2] {
    [
        match usage.until {
            Some(_) => "client::Usage.until=Some",
            None => "client::Usage.until=None",
        },
        match usage.conversations {
            true => "client::Usage.conversations=true",
            false => "client::Usage.conversations=false",
        },
    ]
}
fn usage_listed_forms(ledger: &client::UsageLedger) -> Vec<&'static str> {
    let mut forms = vec![match &ledger.listed {
        None => "client::UsageLedger.listed=None",
        Some(listed) if listed.is_empty() => "client::UsageLedger.listed=Some,none",
        Some(_) => "client::UsageLedger.listed=Some,some",
    }];
    forms.extend((ledger.more_conversations > 0).then_some("client::UsageLedger.more_conversations"));
    forms.extend(ledger.plans.iter().map(|plan| usage_billing_form(&plan.billing)));
    let split = |figures: &client::UsageFigures| {
        !figures.cost.is_empty() && !figures.billed.is_empty() && !figures.subscription.is_empty()
    };
    forms.extend(ledger.rows.iter().any(|row| split(&row.figures)).then_some("client::UsageFigures=every cost"));
    forms
}
const USAGE_BILLING_FORMS_MORE: &[&str] = &[
    "client::Usage.until=Some",
    "client::Usage.until=None",
    "client::Usage.conversations=true",
    "client::Usage.conversations=false",
    "client::UsageLedger.listed=None",
    "client::UsageLedger.listed=Some,none",
    "client::UsageLedger.listed=Some,some",
    "client::UsageLedger.more_conversations",
    "client::UsageFigures=every cost",
];

/// Whether a `QUOTA_READ` names a session and readers
/// (`agents-usage-antigravity`).
fn quota_read_forms(read: &client::QuotaRead) -> [&'static str; 2] {
    [
        match read.session {
            Some(_) => "client::QuotaRead.session=Some",
            None => "client::QuotaRead.session=None",
        },
        match read.readers.is_empty() {
            false => "client::QuotaRead.readers=some",
            true => "client::QuotaRead.readers=none",
        },
    ]
}
const QUOTA_READ_FORMS: &[&str] = &[
    "client::QuotaRead.session=Some",
    "client::QuotaRead.session=None",
    "client::QuotaRead.readers=some",
    "client::QuotaRead.readers=none",
];

/// Whether a `QUOTA`'s limits carry a failure, with a kept value and alone
/// (`agents-usage-antigravity`).
fn quota_failed_forms(quota: &client::Quota) -> Vec<&'static str> {
    quota
        .limits
        .iter()
        .filter(|limits| limits.failed.is_some())
        .map(|limits| match limits.value.is_null() {
            false => "client::UsageLimits.failed=Some,value",
            true => "client::UsageLimits.failed=Some,alone",
        })
        .collect()
}
const QUOTA_FAILED_FORMS: &[&str] = &["client::UsageLimits.failed=Some,value", "client::UsageLimits.failed=Some,alone"];

/// Which of a `USAGE_LEDGER`'s optional parts it has: rows past the bound,
/// a ledger kept aside, a failed save.
fn usage_ledger_forms(ledger: &client::UsageLedger) -> [&'static str; 3] {
    [
        match ledger.more {
            Some(_) => "client::UsageLedger.more=Some",
            None => "client::UsageLedger.more=None",
        },
        match ledger.kept_aside {
            Some(_) => "client::UsageLedger.kept_aside=Some",
            None => "client::UsageLedger.kept_aside=None",
        },
        match ledger.unsaved {
            Some(_) => "client::UsageLedger.unsaved=Some",
            None => "client::UsageLedger.unsaved=None",
        },
    ]
}
const USAGE_LEDGER_FORMS: &[&str] = &[
    "client::UsageLedger.more=Some",
    "client::UsageLedger.more=None",
    "client::UsageLedger.kept_aside=Some",
    "client::UsageLedger.kept_aside=None",
    "client::UsageLedger.unsaved=Some",
    "client::UsageLedger.unsaved=None",
];

/// Whether a `SPAWN_AGENT` requires its directory (`agents-directory-picker`).
fn cwd_required_form(spawn: &client::SpawnAgent) -> &'static str {
    match spawn.cwd_required {
        true => "client::SpawnAgent.cwd_required=true",
        false => "client::SpawnAgent.cwd_required=false",
    }
}
const CWD_REQUIRED_FORMS: &[&str] =
    &["client::SpawnAgent.cwd_required=true", "client::SpawnAgent.cwd_required=false"];

/// Whether a terminal `SPAWN` requires its directory (`profiles-ask-directory`).
fn spawn_cwd_required_form(spawn: &client::Spawn) -> &'static str {
    match spawn.cwd_required {
        true => "client::Spawn.cwd_required=true",
        false => "client::Spawn.cwd_required=false",
    }
}
const SPAWN_CWD_REQUIRED_FORMS: &[&str] = &["client::Spawn.cwd_required=true", "client::Spawn.cwd_required=false"];

/// A session meta's `share` (`agents-shared-process`), when it reads.
fn meta_share(meta: &serde_json::Value) -> Option<holder::Share> {
    holder::SessionMeta::from_value(meta).ok().and_then(|meta| meta.share)
}

/// Whether a `SPAWN_AGENT` or an `AGENT_RESTART` runs its agent alone
/// (`agents-shared-process`, decision 15).
fn spawn_alone_form(spawn: &client::SpawnAgent) -> &'static str {
    match spawn.alone {
        true => "client::SpawnAgent.alone=true",
        false => "client::SpawnAgent.alone=false",
    }
}
fn restart_alone_form(restart: &client::AgentRestart) -> &'static str {
    match restart.alone {
        true => "client::AgentRestart.alone=true",
        false => "client::AgentRestart.alone=false",
    }
}
const ALONE_FORMS: &[&str] = &[
    "client::SpawnAgent.alone=true",
    "client::SpawnAgent.alone=false",
    "client::AgentRestart.alone=true",
    "client::AgentRestart.alone=false",
];

/// Whether a `SPAWN_AGENT` or an `AGENT_RESTART` asks for Brindle's MCP
/// server (`agents-mcp-server`, decision 15).
fn spawn_tools_form(spawn: &client::SpawnAgent) -> &'static str {
    match spawn.tools {
        true => "client::SpawnAgent.tools=true",
        false => "client::SpawnAgent.tools=false",
    }
}
fn restart_tools_form(restart: &client::AgentRestart) -> &'static str {
    match restart.tools {
        true => "client::AgentRestart.tools=true",
        false => "client::AgentRestart.tools=false",
    }
}
const TOOLS_FORMS: &[&str] = &[
    "client::SpawnAgent.tools=true",
    "client::SpawnAgent.tools=false",
    "client::AgentRestart.tools=true",
    "client::AgentRestart.tools=false",
];

/// Whether a directory completion says a bound stopped its read.
fn dirs_partial_form(completion: &client::DirCompletion) -> &'static str {
    match completion.partial {
        true => "client::DirCompletion.partial=true",
        false => "client::DirCompletion.partial=false",
    }
}
const DIRS_PARTIAL_FORMS: &[&str] =
    &["client::DirCompletion.partial=true", "client::DirCompletion.partial=false"];

/// Whether a dismissal names one plan or means them all (`agents-plans`).
fn dismiss_form(dismiss: &client::AgentDismissPlan) -> &'static str {
    match dismiss.plan {
        Some(_) => "client::AgentDismissPlan.plan=Some",
        None => "client::AgentDismissPlan.plan=None",
    }
}
const DISMISS_FORMS: &[&str] = &["client::AgentDismissPlan.plan=Some", "client::AgentDismissPlan.plan=None"];

/// Whether an `AGENT_FILES` says a bound stopped its walk.
fn partial_form(files: &client::AgentFiles) -> &'static str {
    match files.partial {
        true => "client::AgentFiles.partial=true",
        false => "client::AgentFiles.partial=false",
    }
}
const PARTIAL_FORMS: &[&str] = &["client::AgentFiles.partial=true", "client::AgentFiles.partial=false"];

const PERMISSION_OPTION_FORMS: &[&str] = &[
    "client::AgentPermission.option=Some",
    "client::AgentPermission.option=None",
];
forms!(relay_form, RELAY_FORMS, relay::RelayMessage, "relay::RelayMessage::":
    Host, Heartbeat, Error);
forms!(tool_to_core_form, TOOL_TO_CORE_FORMS, tools::ToolToCore, "tools::ToolToCore::": Hello, Send);
forms!(core_to_tool_form, CORE_TO_TOOL_FORMS, tools::CoreToTool, "tools::CoreToTool::": Welcome, Sent, Error);
forms!(file_answer_form, FILE_ANSWER_FORMS, tools::FileAnswer, "tools::FileAnswer::":
    Shown, NotFound, Network, TooSlow, Hidden, LinkTooLarge, LinkPixels, LinkNoSize, LinkNoRoom, LinkTooSlow, LinkFailed);
forms!(policy_form, POLICY_FORMS, Policy, "client::Policy::": Kill, Detach);
forms!(kill_target_form, KILL_TARGET_FORMS, KillTarget, "client::KillTarget::": Session, All);
forms!(previous_form, PREVIOUS_FORMS, Previous, "holder::Previous::": None, Handover, Crash);

/// Whether an `EXIT` says the server lost its session.
fn lost_form(exit: &client::Exit) -> &'static str {
    match exit.lost {
        None => "client::Exit.lost=None",
        Some(_) => "client::Exit.lost=Some",
    }
}
const LOST_FORMS: &[&str] = &["client::Exit.lost=None", "client::Exit.lost=Some"];

/// Whether a held session that exited was ended by a signal.
fn exit_status_form(status: &holder::ExitStatus) -> &'static str {
    match status.code {
        Some(_) => "holder::ExitStatus.code=Some",
        None => "holder::ExitStatus.code=None",
    }
}
const EXIT_STATUS_FORMS: &[&str] = &[
    "holder::ExitStatus.code=Some",
    "holder::ExitStatus.code=None",
];

/// Whether a relay's host frame carries a login environment, and which.
fn login_form(host: &relay::RelayHost) -> &'static str {
    match host.login {
        None => "relay::RelayHost.login=None",
        Some(relay::LoginEnv::Captured(_)) => "relay::RelayHost.login=Captured",
        Some(relay::LoginEnv::Failed(_)) => "relay::RelayHost.login=Failed",
    }
}
const LOGIN_FORMS: &[&str] = &[
    "relay::RelayHost.login=None",
    "relay::RelayHost.login=Captured",
    "relay::RelayHost.login=Failed",
];

/// Whether an `AGENT_PAGE` frame is a fetch's last, and what it says.
fn page_end_form(page: &client::AgentPage) -> &'static str {
    match page.last {
        None => "client::AgentPage.last=None",
        Some(client::PageEnd { more: true }) => "client::AgentPage.last=more",
        Some(client::PageEnd { more: false }) => "client::AgentPage.last=no-more",
    }
}
const PAGE_END_FORMS: &[&str] = &[
    "client::AgentPage.last=None",
    "client::AgentPage.last=more",
    "client::AgentPage.last=no-more",
];

/// Every form some transcript must have.
fn expected_forms() -> Vec<&'static str> {
    [
        TO_CORE_FORMS,
        TO_CLIENT_FORMS,
        TO_HOLDER_FORMS,
        HOLDER_TO_CORE_FORMS,
        RELAY_FORMS,
        LOGIN_FORMS,
        POLICY_FORMS,
        KILL_TARGET_FORMS,
        PREVIOUS_FORMS,
        LOST_FORMS,
        EXIT_STATUS_FORMS,
        ACTIVITY_FORMS,
        SPAWN_MODE_FORMS,
        SHARE_FORMS,
        PERMISSION_OPTION_FORMS,
        PAGE_END_FORMS,
        OPTION_VALUE_FORMS,
        PROMPT_ATTACHMENT_FORMS,
        UPLOAD_KIND_FORMS,
        FIND_FILES_FORMS,
        FIND_DIRS_FORMS,
        CLEAR_FORMS,
        CWD_REQUIRED_FORMS,
        SPAWN_CWD_REQUIRED_FORMS,
        ALONE_FORMS,
        DIRS_PARTIAL_FORMS,
        PARTIAL_FORMS,
        DISMISS_FORMS,
        SUGGESTIONS_FORMS,
        REPLY_FORMS,
        USAGE_FORMS,
        QUOTA_FORMS,
        USAGE_SINCE_FORMS,
        QUOTA_READ_FORMS,
        QUOTA_FAILED_FORMS,
        GIT_FORMS,
        HOME_FORMS,
        SEND_NOW_FORMS,
        REMOTE_FORMS,
        RULES_FORMS,
        RULE_DECISION_FORMS,
        RULE_LIST_FORMS,
        KEPT_RULES_FORMS,
        RULE_TRY_FORMS,
        RULE_TRIED_FORMS,
        RULE_ALLOWS_FORMS,
        PACED_FORMS,
        SMALL_PICTURE_FORMS,
        GIT_COMMAND_FORMS,
        GIT_STATE_FORMS,
        HEAD_FORMS,
        GIT_ANSWER_FORMS,
        USAGE_LEDGER_FORMS,
        BILLING_FORMS,
        USAGE_BILLING_FORMS,
        USAGE_BILLING_FORMS_MORE,
        MANAGE_FORMS,
        ROW_STATE_FORMS,
        BACKGROUND_FORMS,
        GOAL_ACTION_FORMS,
        LIST_PAGE_FORMS,
        TOOLS_FORMS,
        TOOL_TO_CORE_FORMS,
        CORE_TO_TOOL_FORMS,
        FILE_ANSWER_FORMS,
        KEPT_STORE_FORMS,
    ]
    .concat()
}

/// One frame of a transcript, with its sender.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Client(client::ToCore),
    CoreToClient(client::ToClient),
    CoreToHolder(holder::ToHolder),
    Holder(holder::ToCore),
    /// A frame of the relay's own, from `brindle-remote relay`.
    Relay(relay::RelayMessage),
    /// A frame of Brindle's MCP server, from `brindle-remote mcp`.
    Tool(tools::ToolToCore),
    CoreToTool(tools::CoreToTool),
}

impl Step {
    fn sender(&self) -> &'static str {
        match self {
            Self::Client(_) => "client",
            Self::CoreToClient(_) | Self::CoreToHolder(_) | Self::CoreToTool(_) => "core",
            Self::Holder(_) => "holder",
            Self::Relay(_) => "relay",
            Self::Tool(_) => "tool",
        }
    }

    fn encode(&self) -> Frame {
        match self {
            Self::Client(m) => m.encode(),
            Self::CoreToClient(m) => m.encode(),
            Self::CoreToHolder(m) => m.encode(),
            Self::Holder(m) => m.encode(),
            Self::Relay(m) => m.encode(),
            Self::Tool(m) => m.encode(),
            Self::CoreToTool(m) => m.encode(),
        }
        .unwrap()
    }

    fn name(&self) -> String {
        let debug = match self {
            Self::Client(m) => format!("{m:?}"),
            Self::CoreToClient(m) => format!("{m:?}"),
            Self::CoreToHolder(m) => format!("{m:?}"),
            Self::Holder(m) => format!("{m:?}"),
            Self::Relay(m) => format!("Relay{m:?}"),
            Self::Tool(m) => format!("Tool{m:?}"),
            Self::CoreToTool(m) => format!("Tool{m:?}"),
        };
        debug.split('(').next().unwrap().to_string()
    }

    /// The step's variant, such as `client::ToClient::Data`, and the nested
    /// forms it carries (see [`expected_forms`]).
    fn forms(&self) -> Vec<&'static str> {
        match self {
            Self::Client(message) => {
                let mut forms = vec![to_core_form(message)];
                if let client::ToCore::Spawn(spawn) = message {
                    forms.push(policy_form(&spawn.policy));
                    forms.push(spawn_cwd_required_form(spawn));
                }
                if let client::ToCore::Kill(kill) = message {
                    forms.push(kill_target_form(&kill.target));
                }
                if let client::ToCore::SpawnAgent(spawn) = message {
                    forms.push(policy_form(&spawn.policy));
                }
                if let client::ToCore::AgentPermission(answer) = message {
                    forms.push(permission_option_form(answer));
                }
                if let client::ToCore::AgentSetOption(set) = message {
                    forms.push(option_value_form(&set.value));
                }
                if let client::ToCore::AgentPrompt(prompt) = message {
                    forms.extend(prompt.attachments.iter().map(prompt_attachment_form));
                }
                if let client::ToCore::AgentUploadBegin(begin) = message {
                    forms.push(upload_kind_form(&begin.kind));
                    forms.push(acks_form(begin));
                }
                if let client::ToCore::AgentReadAttachment(read) = message {
                    forms.push(kept_store_form(&read.store));
                    forms.push(length_form(read));
                    forms.push(within_form(read));
                }
                if let client::ToCore::AgentDismissPlan(dismiss) = message {
                    forms.push(dismiss_form(dismiss));
                }
                if let client::ToCore::SpawnAgent(spawn) = message {
                    forms.push(cwd_required_form(spawn));
                    forms.push(suggestions_form(&spawn.suggestions));
                    forms.push(spawn_alone_form(spawn));
                    forms.push(spawn_tools_form(spawn));
                    forms.push(spawn_rules_form(spawn));
                    forms.push(billing_form(&spawn.billing));
                }
                if let client::ToCore::AgentChoose(choose) = message {
                    forms.push(suggestions_form(&choose.suggestions));
                }
                if let client::ToCore::AgentRestart(restart) = message {
                    forms.push(suggestions_form(&restart.suggestions));
                    forms.push(restart_alone_form(restart));
                    forms.push(restart_tools_form(restart));
                    forms.push(billing_form(&restart.billing));
                }
                if let client::ToCore::AgentReply(reply) = message {
                    forms.push(reply_form(&reply.reply));
                }
                if let client::ToCore::Usage(usage) = message {
                    forms.push(usage_since_form(usage));
                    forms.extend(usage_span_forms(usage));
                }
                if let client::ToCore::QuotaRead(read) = message {
                    forms.extend(quota_read_forms(read));
                }
                if let client::ToCore::GitStatus(status) = message {
                    forms.push(git_command_form(status));
                }
                if let client::ToCore::AgentFork(fork) = message {
                    forms.push(fork_entry_form(fork));
                }
                if let client::ToCore::AgentArchive(archive) = message {
                    forms.push(archive_form(archive));
                }
                if let client::ToCore::AgentList(list) = message {
                    forms.push(list_archived_form(list));
                }
                if let client::ToCore::AgentWatch(watch) = message {
                    forms.push(watch_form(watch));
                }
                if let client::ToCore::AgentGoal(goal) = message {
                    forms.push(goal_action_form(&goal.action));
                }
                if let client::ToCore::AgentRemote(remote) = message {
                    forms.push(remote_on_form(remote));
                }
                if let client::ToCore::AgentRules(rules) = message {
                    forms.push(rules_session_form(rules));
                    forms.extend(rules_forms(&rules.rules));
                }
                if let client::ToCore::AgentRulesPause(pause) = message {
                    forms.push(rules_paused_form(pause));
                }
                if let client::ToCore::AgentRuleTry(ask) = message {
                    forms.push(rule_try_form(ask));
                    forms.extend(thread_form(ask.thread, "client::AgentRuleTry.thread=Some"));
                }
                if let client::ToCore::AgentFetch(fetch) = message {
                    forms.extend(thread_form(fetch.thread, "client::AgentFetch.thread=Some"));
                }
                if let client::ToCore::AgentPermission(answer) = message {
                    forms.extend(thread_form(answer.thread, "client::AgentPermission.thread=Some"));
                }
                forms
            }
            Self::CoreToClient(message) => {
                let mut forms = vec![to_client_form(message)];
                if let client::ToClient::Exit(exit) = message {
                    forms.push(lost_form(exit));
                }
                if let client::ToClient::Welcome(welcome) = message {
                    forms.push(find_files_form(welcome));
                    forms.push(find_dirs_form(welcome));
                    forms.push(clear_form(welcome));
                    forms.push(usage_form(welcome));
                    forms.push(manage_form(welcome));
                    forms.push(background_form(welcome));
                    forms.push(quota_form(welcome));
                    forms.push(git_form(welcome));
                    forms.push(home_form(welcome));
                    forms.push(send_now_form(welcome));
                    forms.push(remote_form(welcome));
                    forms.push(rules_offer_form(welcome));
                    forms.push(paced_form(welcome));
                    forms.push(small_pictures_form(welcome));
                }
                if let client::ToClient::Error(error) = message {
                    forms.push(no_picture_form(error));
                }
                if let client::ToClient::Git(git) = message {
                    forms.extend(git_answer_forms(git));
                }
                if let client::ToClient::AgentRuleTried(answer) = message {
                    forms.extend(rule_tried_forms(&answer.tried));
                }
                if let client::ToClient::Transcript(transcript) = message {
                    forms.extend(thread_form(transcript.thread, "client::Transcript.thread=Some"));
                    forms.extend(list_page_forms(&transcript.events));
                }
                if let client::ToClient::AgentPage(page) = message {
                    forms.extend(thread_form(page.thread, "client::AgentPage.thread=Some"));
                }
                if let client::ToClient::AgentConversations(conversations) = message {
                    forms.push(index_form(conversations));
                    forms.extend(conversations.conversations.iter().filter_map(|row| row.state.as_ref()).map(row_state_form));
                }
                if let client::ToClient::UsageLedger(ledger) = message {
                    forms.extend(usage_ledger_forms(ledger));
                    forms.extend(usage_listed_forms(ledger));
                }
                if let client::ToClient::Quota(quota) = message {
                    forms.extend(quota_failed_forms(quota));
                }
                if let client::ToClient::Dirs(dirs) = message
                    && let Some(completion) = &dirs.complete
                {
                    forms.push(dirs_partial_form(completion));
                }
                if let client::ToClient::AgentFiles(files) = message {
                    forms.push(partial_form(files));
                }
                if let client::ToClient::AgentPage(page) = message {
                    forms.push(page_end_form(page));
                }
                if let client::ToClient::Sessions(sessions) = message {
                    forms.extend(
                        sessions
                            .sessions
                            .iter()
                            .map(|info| policy_form(&info.policy)),
                    );
                    forms.extend(
                        sessions
                            .sessions
                            .iter()
                            .filter_map(|info| info.agent.as_ref())
                            .map(|agent| activity_form(&agent.activity)),
                    );
                }
                forms
            }
            Self::CoreToHolder(message) => {
                let mut forms = vec![to_holder_form(message)];
                let meta = match message {
                    holder::ToHolder::SpawnPipes(spawn) => Some(&spawn.meta),
                    holder::ToHolder::SpawnRecord(record) => Some(&record.meta),
                    holder::ToHolder::Spawn(spawn) => Some(&spawn.meta),
                    holder::ToHolder::SetMeta(update) => Some(&update.meta),
                    _ => None,
                };
                forms.extend(meta.and_then(meta_share).map(|share| share_form(&share)));
                let read = meta.and_then(|meta| holder::SessionMeta::from_value(meta).ok());
                forms.extend(read.and_then(|meta| meta.rules).map(|rules| kept_rules_form(&rules)));
                forms
            }
            Self::Holder(message) => {
                let mut forms = vec![holder_to_core_form(message)];
                if let holder::ToCore::Welcome(welcome) = message {
                    forms.push(previous_form(&welcome.previous));
                    forms.extend(
                        welcome
                            .sessions
                            .iter()
                            .filter_map(|held| held.exit.as_ref())
                            .map(exit_status_form),
                    );
                    forms.extend(welcome.sessions.iter().map(|held| spawn_mode_form(&held.mode)));
                    forms.extend(
                        welcome
                            .sessions
                            .iter()
                            .filter_map(|held| meta_share(&held.meta))
                            .map(|share| share_form(&share)),
                    );
                }
                forms
            }
            Self::Relay(message) => {
                let mut forms = vec![relay_form(message)];
                if let relay::RelayMessage::Host(host) = message {
                    forms.push(login_form(host));
                }
                forms
            }
            Self::Tool(message) => vec![tool_to_core_form(message)],
            Self::CoreToTool(message) => {
                let mut forms = vec![core_to_tool_form(message)];
                if let tools::CoreToTool::Sent(sent) = message {
                    forms.extend(sent.files().iter().map(file_answer_form));
                }
                forms
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Protocol {
    /// Client protocol 1.
    Client,
    /// Client protocol 2: the same frames plus `PROCESS`, and `HELLO`'s
    /// `linger_secs` and `process_info`.
    Client2,
    /// Client protocol 3: protocol 2 plus `SET_LAYOUT`.
    Client3,
    /// Client protocol 4: protocol 3 plus agent sessions and `TRANSCRIPT`.
    Client4,
    /// The link to a `brindle-remote relay`: the client protocol and the
    /// relay's own frames.
    Relay,
    /// The tool protocol, on the socket clients use.
    Tool,
    Holder,
}

impl Protocol {
    fn decode(self, sender: &str, frame: &Frame) -> std::io::Result<Step> {
        Ok(match (self, sender) {
            (Self::Client | Self::Client2 | Self::Client3 | Self::Client4 | Self::Relay, "client") => {
                Step::Client(client::ToCore::decode(frame)?)
            }
            (Self::Client | Self::Client2 | Self::Client3 | Self::Client4 | Self::Relay, "core") => {
                Step::CoreToClient(client::ToClient::decode(frame)?)
            }
            (Self::Relay, "relay") => Step::Relay(relay::RelayMessage::decode(frame)?),
            (Self::Tool, "tool") => Step::Tool(tools::ToolToCore::decode(frame)?),
            (Self::Tool, "core") => Step::CoreToTool(tools::CoreToTool::decode(frame)?),
            (Self::Holder, "core") => Step::CoreToHolder(holder::ToHolder::decode(frame)?),
            (Self::Holder, "holder") => Step::Holder(holder::ToCore::decode(frame)?),
            _ => panic!("unknown sender {sender:?}"),
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::Client => "protocol 1 (client <-> core)",
            Self::Client2 => "protocol 2 (client <-> core)",
            Self::Client3 => "protocol 3 (client <-> core)",
            Self::Client4 => "protocol 4 (client <-> core)",
            Self::Relay => "relay link (Brindle <-> brindle-remote relay)",
            Self::Tool => "tool protocol 1 (brindle-remote mcp <-> core)",
            Self::Holder => "H1 (core <-> holder)",
        }
    }
}

struct Transcript {
    name: &'static str,
    protocol: Protocol,
    about: &'static str,
    steps: Vec<Step>,
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.hex"))
}

/// Shows a payload for a comment: JSON as text, binary as its session id and
/// the rest escaped.
fn describe(name: &str, frame: &Frame) -> String {
    if name.starts_with("Relay") && frame.payload.is_empty() {
        return "(empty)".to_string();
    }
    if frame.payload.first() == Some(&b'{')
        && let Ok(text) = std::str::from_utf8(&frame.payload)
    {
        return text.to_string();
    }
    let (session, rest) = frame.payload.split_at(4.min(frame.payload.len()));
    let session = u32::from_be_bytes(session.try_into().unwrap_or([0; 4]));
    if name.ends_with("End") {
        if let Ok(covers) = <[u8; 8]>::try_from(rest) {
            return format!("session {session}, covers {}", u64::from_be_bytes(covers));
        }
        return format!("session {session}");
    }
    if let (true, Ok(len)) = (name.ends_with("Begin"), <[u8; 8]>::try_from(rest)) {
        return format!("session {session}, len {}", u64::from_be_bytes(len));
    }
    let rest: String = rest
        .iter()
        .flat_map(|b| std::ascii::escape_default(*b))
        .map(char::from)
        .collect();
    format!("session {session} \"{rest}\"")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn render(transcript: &Transcript) -> String {
    let mut out = format!(
        "# {}: {}\n# {}\n# Each frame is `<sender> <type> <length> <payload>` in hex. Generated by\n# tests/transcripts.rs with BRINDLE_REGEN_FIXTURES=1; don't edit by hand.\n",
        transcript.protocol.title(),
        transcript.name,
        transcript.about,
    );
    for step in &transcript.steps {
        let frame = step.encode();
        let _ = writeln!(
            out,
            "\n# {} {}",
            step.name(),
            describe(&step.name(), &frame)
        );
        let _ = writeln!(
            out,
            "{} {:02x} {:08x} {}",
            step.sender(),
            frame.msg_type,
            frame.payload.len(),
            hex(&frame.payload)
        );
    }
    out
}

fn parse(transcript: &Transcript, text: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("{} line {}", transcript.name, number + 1);
        let (sender, digits) = line
            .split_once(' ')
            .unwrap_or_else(|| panic!("{at}: no sender"));
        let digits: String = digits.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(digits.is_ascii(), "{at}: not hex");
        assert!(digits.len().is_multiple_of(2), "{at}: odd hex length");
        let bytes: Vec<u8> = (0..digits.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&digits[i..i + 2], 16)
                    .unwrap_or_else(|_| panic!("{at}: bad hex"))
            })
            .collect();
        let mut reader = bytes.as_slice();
        let frame = Frame::read_from(&mut reader).unwrap_or_else(|e| panic!("{at}: {e}"));
        assert!(reader.is_empty(), "{at}: bytes after the frame");
        let step = transcript
            .protocol
            .decode(sender, &frame)
            .unwrap_or_else(|e| panic!("{at}: {e}"));
        steps.push(step);
    }
    steps
}

static REGENERATE: Once = Once::new();

/// Why a fixture that differs from its transcript can't just be rewritten.
const FROZEN: &str = "shipped fixtures are frozen (process R5): add a new transcript instead, \
     or, if this fixture never shipped, delete it and regenerate with BRINDLE_REGEN_FIXTURES=1";

/// Every transcript and its fixture's text. With `BRINDLE_REGEN_FIXTURES=1`,
/// the fixtures that don't exist yet are written first; an existing one is
/// never rewritten.
fn read_fixtures() -> Vec<(Transcript, String)> {
    let transcripts = transcripts();
    REGENERATE.call_once(|| {
        if std::env::var_os("BRINDLE_REGEN_FIXTURES").is_some_and(|v| v == "1") {
            for transcript in &transcripts {
                let path = fixture_path(transcript.name);
                if path.exists() {
                    continue;
                }
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, render(transcript)).unwrap();
            }
        }
    });
    transcripts
        .into_iter()
        .map(|transcript| {
            let path = fixture_path(transcript.name);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!(
                    "{}: {e}; regenerate with BRINDLE_REGEN_FIXTURES=1",
                    path.display()
                )
            });
            (transcript, text)
        })
        .collect()
}

#[test]
fn fixtures_decode_to_the_expected_messages() {
    for (transcript, text) in read_fixtures() {
        let decoded = parse(&transcript, &text);
        assert_eq!(
            decoded.len(),
            transcript.steps.len(),
            "{}: frame count",
            transcript.name
        );
        for (index, (got, want)) in decoded.iter().zip(&transcript.steps).enumerate() {
            assert_eq!(got, want, "{} frame {}", transcript.name, index + 1);
        }
    }
}

#[test]
fn encoding_the_messages_reproduces_the_fixtures() {
    for (transcript, text) in read_fixtures() {
        let rendered = render(&transcript);
        for (index, (got, want)) in rendered
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .zip(
                text.lines()
                    .filter(|l| !l.is_empty() && !l.starts_with('#')),
            )
            .enumerate()
        {
            assert_eq!(
                got,
                want,
                "{} frame {}: encoding changed; {FROZEN}",
                transcript.name,
                index + 1
            );
        }
        assert_eq!(
            rendered, text,
            "{}: the fixture differs from its transcript; {FROZEN}",
            transcript.name
        );
    }
}

#[test]
fn every_message_variant_and_form_appears_in_a_transcript() {
    let seen: BTreeSet<&str> = transcripts()
        .iter()
        .flat_map(|transcript| transcript.steps.iter().flat_map(Step::forms))
        .collect();
    let missing: Vec<&str> = expected_forms()
        .into_iter()
        .filter(|form| !seen.contains(form))
        .collect();
    assert!(
        missing.is_empty(),
        "no transcript has {}",
        missing.join(", ")
    );
}

/// Every session meta the fixtures carry (in `SPAWN`, `SET_META` and
/// `WELCOME`'s sessions) is one the next core reads whole: none is refused
/// by `SessionMeta::from_value`.
#[test]
fn every_meta_in_the_fixtures_is_read_whole() {
    let mut read = 0;
    for (transcript, text) in read_fixtures() {
        for step in parse(&transcript, &text) {
            let metas: Vec<serde_json::Value> = match step {
                Step::CoreToHolder(holder::ToHolder::Spawn(spawn)) => vec![spawn.meta],
                Step::CoreToHolder(holder::ToHolder::SpawnPipes(spawn)) => vec![spawn.meta],
                Step::CoreToHolder(holder::ToHolder::SpawnRecord(record)) => vec![record.meta],
                Step::CoreToHolder(holder::ToHolder::SetMeta(update)) => vec![update.meta],
                Step::Holder(holder::ToCore::Welcome(welcome)) => {
                    welcome.sessions.into_iter().map(|held| held.meta).collect()
                }
                _ => Vec::new(),
            };
            for meta in metas {
                let decoded = holder::SessionMeta::from_value(&meta);
                assert!(decoded.is_ok(), "{}: {meta}: {decoded:?}", transcript.name);
                read += 1;
            }
        }
    }
    assert!(read > 0, "the fixtures carry no meta");
}

// The transcripts.

const TOKEN: &str = "6c1f0e9a2b7d4c35";
const KEY: &str = "9f2c41d07a5b3e86c1d4f0a2b7e95c13";

fn c(m: client::ToCore) -> Step {
    Step::Client(m)
}
fn s(m: client::ToClient) -> Step {
    Step::CoreToClient(m)
}
fn ch(m: holder::ToHolder) -> Step {
    Step::CoreToHolder(m)
}
fn h(m: holder::ToCore) -> Step {
    Step::Holder(m)
}

fn hello(token: &str) -> Step {
    c(client::ToCore::Hello(client::Hello {
        min: 1,
        max: 1,
        client_version: "0.3.0".into(),
        client_token: token.into(),
        ..Default::default()
    }))
}

/// What a protocol-2 client sends from a remote host: it lingers and wants
/// process info.
fn hello_2(token: &str) -> Step {
    c(client::ToCore::Hello(client::Hello {
        min: 1,
        max: 2,
        client_version: "0.4.0".into(),
        client_token: token.into(),
        linger_secs: 300,
        process_info: true,
    }))
}

fn welcome_2() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 2,
        core_version: "0.4.0".into(),
        core_build: "c2e1".into(),
        pid: 4242,
        holder_protocols: vec![1, 2],
        find_files: false,
        find_dirs: false,
        clear: false,
        usage: false,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn process(session: u32, name: Option<&str>, cwd: Option<&str>) -> Step {
    s(client::ToClient::Process(client::Process {
        session,
        name: name.map(Into::into),
        cwd: cwd.map(Into::into),
    }))
}

/// The versions a core that still speaks only protocol 1 answers with.
const CORE_PROTOCOL_1: VersionRange = VersionRange::new(1, 1);

fn welcome() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 1,
        core_version: "0.3.0".into(),
        core_build: "b1d0".into(),
        pid: 4242,
        holder_protocols: vec![1],
        find_files: false,
        find_dirs: false,
        clear: false,
        usage: false,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn input(session: u32, bytes: &[u8]) -> Step {
    c(client::ToCore::Data(client::Data {
        session,
        bytes: bytes.to_vec(),
    }))
}

fn output(session: u32, bytes: &[u8]) -> Step {
    s(client::ToClient::Data(client::Data {
        session,
        bytes: bytes.to_vec(),
    }))
}

fn spawn(req: u64, command: &str, policy: Policy) -> Step {
    c(client::ToCore::Spawn(spawn_message(req, command, policy)))
}

fn spawn_message(req: u64, command: &str, policy: Policy) -> client::Spawn {
    client::Spawn {
        req,
        command: Some(command.into()),
        args: vec!["-l".into()],
        cwd: Some("/home/u".into()),
        env: BTreeMap::from([
            ("HOME".into(), "/home/u".into()),
            ("TERM".into(), "xterm-256color".into()),
        ]),
        cols: 80,
        rows: 24,
        cell_w: 9,
        cell_h: 18,
        scrollback: 10_000,
        policy,
        profile: None,
        cwd_required: false,
    }
}

fn spawned(req: u64, session: u32, pid: u32) -> Step {
    s(client::ToClient::Spawned(client::Spawned {
        req,
        session,
        pid,
        key: String::new(),
    }))
}

fn exit(session: u32, code: Option<i32>) -> Step {
    s(client::ToClient::Exit(client::Exit { session, code, lost: None }))
}

fn error(req: Option<u64>, session: Option<u32>, message: &str) -> Step {
    s(client::ToClient::Error(client::ErrorMessage {
        req,
        session,
        message: message.into(),
        picture: None,
    }))
}

fn replay(req: Option<u64>, session: u32, pid: u32, screen: &[&[u8]]) -> Vec<Step> {
    let mut steps = vec![s(client::ToClient::ReplayStart(client::ReplayStart {
        req,
        session,
        pid,
    }))];
    steps.extend(screen.iter().map(|bytes| output(session, bytes)));
    steps.push(s(client::ToClient::ReplayEnd(client::SessionRef {
        session,
    })));
    steps
}

fn meta(policy: &str, command: &str) -> serde_json::Value {
    json!({
        "command": command,
        "cwd": "/home/u",
        "owner": TOKEN,
        "policy": policy,
        "scrollback": 10000,
    })
}

fn holder_hello(instance: u64) -> Step {
    ch(holder::ToHolder::Hello(holder::Hello {
        min: 1,
        max: 1,
        core_build: "b1d0".into(),
        instance,
    }))
}

fn checkpoint_to_holder(session: u32, bytes: &[u8], chunk_len: usize, covers: u64) -> Vec<Step> {
    let (begin, chunks, _) = holder::split(session, bytes, chunk_len);
    std::iter::once(holder::ToHolder::CheckpointBegin(begin))
        .chain(chunks.into_iter().map(holder::ToHolder::CheckpointChunk))
        .chain(std::iter::once(holder::ToHolder::CheckpointEnd(
            holder::CheckpointEnd { session, covers },
        )))
        .map(ch)
        .collect()
}

fn adopted(session: u32, checkpoint: &[u8], tail: &[u8], chunk_len: usize) -> Vec<Step> {
    let (begin, chunks, end) = holder::split(session, checkpoint, chunk_len);
    let mut steps: Vec<Step> = std::iter::once(holder::ToCore::CheckpointBegin(begin))
        .chain(chunks.into_iter().map(holder::ToCore::CheckpointChunk))
        .chain(std::iter::once(holder::ToCore::CheckpointEnd(end)))
        .map(h)
        .collect();
    let (begin, chunks, end) = holder::split(session, tail, chunk_len);
    steps.extend(
        std::iter::once(holder::ToCore::TailBegin(begin))
            .chain(chunks.into_iter().map(holder::ToCore::TailChunk))
            .chain(std::iter::once(holder::ToCore::TailEnd(end)))
            .map(h),
    );
    steps
}

const CHECKPOINT: &[u8] = b"\x1bc$ make\r\nok\r\n\x1b]133;A\x07$ \x1b[?2004h";

fn transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-spawn-io",
            protocol: Protocol::Client,
            about: "Handshake, a session's I/O, resize and exit, a failed spawn, and a close.",
            steps: vec![
                hello(TOKEN),
                welcome(),
                spawn(1, "/bin/bash", Policy::Kill),
                spawned(1, 1, 5000),
                output(1, b"$ "),
                input(1, b"echo hi\r"),
                output(1, b"echo hi\r\nhi\r\n$ "),
                c(client::ToCore::Resize(client::Resize {
                    session: 1,
                    cols: 120,
                    rows: 40,
                    cell_w: 9,
                    cell_h: 18,
                })),
                input(1, b"exit 3\r"),
                exit(1, Some(3)),
                spawn(2, "/nonexistent", Policy::Kill),
                error(
                    Some(2),
                    None,
                    "cannot run /nonexistent: No such file or directory (os error 2)",
                ),
                spawn(3, "/bin/bash", Policy::Kill),
                spawned(3, 2, 5001),
                c(client::ToCore::Close(client::SessionRef { session: 2 })),
                exit(2, None),
            ],
        },
        Transcript {
            name: "client-attach",
            protocol: Protocol::Client,
            about: "Attaching to a detached session with its replay, detaching, and an attach refused.",
            steps: [
                vec![
                    hello(TOKEN),
                    welcome(),
                    c(client::ToCore::Attach(client::Attach {
                        req: 1,
                        session: 3,
                        cols: 100,
                        rows: 30,
                        page: None,
                    })),
                ],
                replay(
                    Some(1),
                    3,
                    5003,
                    &[
                        b"\x1bc\x1b[?1049h\x1b[1;1H\x1b[7m htop \x1b[m",
                        b"\x1b[?1000h\x1b[?1006h\x1b[5;9H",
                    ],
                ),
                vec![
                    output(3, b"\x1b[2;1HCPU 3%"),
                    input(3, b"q"),
                    c(client::ToCore::Detach(client::Detach {
                        session: 3,
                        layout: None,
                    })),
                    c(client::ToCore::Attach(client::Attach {
                        req: 2,
                        session: 4,
                        cols: 100,
                        rows: 30,
                        page: None,
                    })),
                    error(Some(2), Some(4), "session 4 is attached"),
                ],
            ]
            .concat(),
        },
        Transcript {
            name: "client-layout",
            protocol: Protocol::Client,
            about: "A quitting client detaches a split tab's sessions with the tab's layout; a later client lists it, and attaching clears it.",
            steps: {
                // Keys in sorted order, which is how they encode whether or
                // not serde_json's `preserve_order` is on (feature
                // unification turns it on in a workspace build).
                let layout = json!({
                    "index": 0,
                    "origin": "1f2e-9a",
                    "title": "logs",
                    "v": 1,
                    "zones": {
                        "first": {"active": true, "key": KEY},
                        "second": {"key": "3c0b7e2f5a9d4186b2e7c0f19d3a5b48"},
                        "split": "horizontal",
                    },
                });
                let listed = |session: u32, key: &str, layout: Option<serde_json::Value>| client::SessionInfo {
                    session,
                    pid: 5000 + session,
                    command: "bash -l".into(),
                    policy: Policy::Detach,
                    cols: 80,
                    rows: 24,
                    key: key.into(),
                    started: 1_794_000_000,
                    profile: Some("Shell".into()),
                    layout,
                    ..Default::default()
                };
                vec![
                    hello(TOKEN),
                    welcome(),
                    c(client::ToCore::Detach(client::Detach { session: 1, layout: Some(layout.clone()) })),
                    c(client::ToCore::Detach(client::Detach { session: 2, layout: Some(layout.clone()) })),
                    c(client::ToCore::List(client::Request { req: 1 })),
                    s(client::ToClient::Sessions(client::Sessions {
                        req: 1,
                        sessions: vec![
                            listed(1, KEY, Some(layout.clone())),
                            listed(2, "3c0b7e2f5a9d4186b2e7c0f19d3a5b48", Some(layout)),
                        ],
                    })),
                    c(client::ToCore::Attach(client::Attach { req: 2, session: 1, cols: 80, rows: 24, page: None })),
                    s(client::ToClient::ReplayStart(client::ReplayStart { req: Some(2), session: 1, pid: 5001 })),
                    s(client::ToClient::ReplayEnd(client::SessionRef { session: 1 })),
                    c(client::ToCore::List(client::Request { req: 3 })),
                    s(client::ToClient::Sessions(client::Sessions {
                        req: 3,
                        sessions: vec![client::SessionInfo { attached: true, ..listed(1, KEY, None) }],
                    })),
                ]
            },
        },
        Transcript {
            name: "client-set-layout",
            protocol: Protocol::Client3,
            about: "Protocol 3: a client keeps an attached session's layout current with SET_LAYOUT; one for a session it hasn't attached is refused.",
            steps: {
                // Keys in sorted order (see client-layout).
                let layout = |index: u32| {
                    json!({"index": index, "origin": "1f2e-9a", "v": 1, "zones": {"active": true, "key": KEY}})
                };
                vec![
                    c(client::ToCore::Hello(client::Hello {
                        min: 1,
                        max: 3,
                        client_version: "0.5.0".into(),
                        client_token: TOKEN.into(),
                        ..Default::default()
                    })),
                    s(client::ToClient::Welcome(client::Welcome {
                        protocol: 3,
                        core_version: "0.5.0".into(),
                        core_build: "d3f2".into(),
                        pid: 4242,
                        holder_protocols: vec![2],
                        find_files: false,
                        find_dirs: false,
                        clear: false,
                        usage: false,
                        manage: false,
                        background: false,
                        quota: false,
                        git: false,
                        home: None,
                        send_now: false,
                        paced: false,
                        small_pictures: false,
                        remote: false,
                        rules: false,
                    })),
                    c(client::ToCore::SetLayout(client::SetLayout { session: 1, layout: Some(layout(0)) })),
                    c(client::ToCore::SetLayout(client::SetLayout { session: 1, layout: Some(layout(1)) })),
                    c(client::ToCore::SetLayout(client::SetLayout { session: 9, layout: Some(layout(0)) })),
                    error(None, Some(9), "session 9 isn't attached to this client"),
                    c(client::ToCore::SetLayout(client::SetLayout { session: 1, layout: None })),
                ]
            },
        },
        Transcript {
            name: "client-reconnect",
            protocol: Protocol::Client,
            about: "A client reconnecting with its token after a core restart gets each session's replay.",
            steps: [
                vec![hello(TOKEN), welcome()],
                replay(None, 1, 5000, &[b"\x1bc$ ls\r\na  b\r\n$ "]),
                replay(None, 2, 5001, &[b"\x1bc\x1b[?1049h", b"\x1b[H vim "]),
                vec![input(1, b"pwd\r"), output(1, b"pwd\r\n/home/u\r\n$ ")],
            ]
            .concat(),
        },
        Transcript {
            name: "client-management",
            protocol: Protocol::Client,
            about: "The management commands: list, kill, status, a refused reparent, step-down and stop.",
            steps: vec![
                hello("9e8d7c6b5a493827"),
                welcome(),
                c(client::ToCore::List(client::Request { req: 1 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 1,
                    sessions: vec![
                        client::SessionInfo {
                            session: 1,
                            pid: 5000,
                            attached: true,
                            command: "bash -l".into(),
                            cwd: Some("/home/u".into()),
                            policy: Policy::Kill,
                            cols: 80,
                            rows: 24,
                            ..Default::default()
                        },
                        client::SessionInfo {
                            session: 3,
                            pid: 5003,
                            attached: false,
                            command: "htop".into(),
                            cwd: Some("/tmp".into()),
                            policy: Policy::Detach,
                            cols: 100,
                            rows: 30,
                            ..Default::default()
                        },
                    ],
                })),
                c(client::ToCore::Kill(client::Kill {
                    req: 2,
                    target: KillTarget::Session(3),
                })),
                s(client::ToClient::Ok(client::Request { req: 2 })),
                c(client::ToCore::Kill(client::Kill {
                    req: 3,
                    target: KillTarget::Session(99),
                })),
                error(Some(3), Some(99), "no session 99"),
                c(client::ToCore::Status(client::Request { req: 4 })),
                s(client::ToClient::ServerStatus(client::ServerStatus {
                    req: 4,
                    core_version: "0.3.0".into(),
                    core_build: "b1d0".into(),
                    protocols: CORE_PROTOCOL_1,
                    holder_protocols: VersionRange::new(1, 1),
                    pid: 4242,
                    uptime_secs: 3600,
                    clients: 2,
                    holders: vec![
                        client::HolderStatus {
                            pid: 4243,
                            build: "b1d0".into(),
                            protocol: 1,
                            sessions: 1,
                            draining: false,
                        },
                        client::HolderStatus {
                            pid: 4100,
                            build: "a0c9".into(),
                            protocol: 1,
                            sessions: 1,
                            draining: true,
                        },
                    ],
                })),
                c(client::ToCore::Reparent(client::Reparent {
                    session: 1,
                    hwnd: 0x0003_04a2,
                })),
                error(None, Some(1), "REPARENT is not supported on Linux"),
                c(client::ToCore::Kill(client::Kill {
                    req: 5,
                    target: KillTarget::All,
                })),
                s(client::ToClient::Ok(client::Request { req: 5 })),
                c(client::ToCore::StepDown(client::Request { req: 6 })),
                s(client::ToClient::Ok(client::Request { req: 6 })),
                c(client::ToCore::Stop(client::Request { req: 7 })),
                s(client::ToClient::Ok(client::Request { req: 7 })),
            ],
        },
        Transcript {
            name: "client-hello-refused",
            protocol: Protocol::Client,
            about: "A client whose versions the core doesn't speak (here a protocol-1 core) gets an ERROR naming both ranges.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 2,
                    max: 3,
                    client_version: "0.9.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                error(
                    None,
                    None,
                    &client::negotiate(VersionRange::new(2, 3), CORE_PROTOCOL_1)
                        .unwrap_err()
                        .to_string(),
                ),
            ],
        },
        Transcript {
            name: "client-process-info",
            protocol: Protocol::Client2,
            about: "Protocol 2: a HELLO asking for linger and process info, PROCESS on changes, and the owner state in a list.",
            steps: vec![
                hello_2(TOKEN),
                welcome_2(),
                c(client::ToCore::Spawn(client::Spawn {
                    profile: Some("A8".into()),
                    ..spawn_message(1, "/bin/bash", Policy::Detach)
                })),
                spawned(1, 1, 5000),
                process(1, Some("bash"), Some("/home/u")),
                input(1, b"sleep 30\r"),
                process(1, Some("sleep"), None),
                c(client::ToCore::List(client::Request { req: 2 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 2,
                    sessions: vec![
                        client::SessionInfo {
                            session: 1,
                            pid: 5000,
                            attached: true,
                            command: "/bin/bash -l".into(),
                            policy: Policy::Detach,
                            cols: 80,
                            rows: 24,
                            owned: true,
                            ..Default::default()
                        },
                        client::SessionInfo {
                            session: 2,
                            pid: 5001,
                            command: "htop".into(),
                            policy: Policy::Detach,
                            cols: 100,
                            rows: 30,
                            owned: true,
                            detached_secs: 125,
                            ..Default::default()
                        },
                    ],
                })),
            ],
        },
        Transcript {
            name: "client-old-core",
            protocol: Protocol::Client2,
            about: "A protocol-1 and 2 client's HELLO to a core that speaks only 1: it is answered with protocol 1 and gets no PROCESS.",
            steps: vec![
                hello_2(TOKEN),
                welcome(),
                spawn(1, "/bin/bash", Policy::Kill),
                spawned(1, 1, 5000),
                output(1, b"$ "),
            ],
        },
        Transcript {
            name: "relay-link",
            protocol: Protocol::Relay,
            about: "A relay's link: its host frame, the client protocol piped through, and a heartbeat.",
            steps: vec![
                Step::Relay(relay::RelayMessage::Host(relay::RelayHost {
                    version: "0.4.0".into(),
                    build: "c2e1".into(),
                    env: BTreeMap::from([
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                        ("SHELL".into(), "/bin/bash".into()),
                    ]),
                    shell: "/bin/bash".into(),
                    home: "/home/u".into(),
                    server_dir: "/run/user/1000/brindle".into(),
                    core_pid: 4242,
                    login: None,
                })),
                hello_2(TOKEN),
                welcome_2(),
                Step::Relay(relay::RelayMessage::Heartbeat),
                spawn(1, "/bin/bash", Policy::Detach),
                spawned(1, 1, 5000),
                process(1, Some("bash"), Some("/home/u")),
                Step::Relay(relay::RelayMessage::Heartbeat),
            ],
        },
        Transcript {
            name: "relay-host-login",
            protocol: Protocol::Relay,
            about: "A relay started with --login-environment reports the login shell's environment, and on another connection why it wasn't read.",
            steps: vec![
                Step::Relay(relay::RelayMessage::Host(relay::RelayHost {
                    version: "0.5.0".into(),
                    build: "d3f2".into(),
                    env: BTreeMap::from([
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                        ("SHELL".into(), "/bin/bash".into()),
                    ]),
                    shell: "/bin/bash".into(),
                    home: "/home/u".into(),
                    server_dir: "/run/user/1000/brindle".into(),
                    core_pid: 4242,
                    login: Some(relay::LoginEnv::Captured(BTreeMap::from([
                        ("EDITOR".into(), "vim".into()),
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/home/u/.local/bin:/usr/local/bin:/usr/bin".into()),
                        ("SHELL".into(), "/bin/bash".into()),
                    ]))),
                })),
                Step::Relay(relay::RelayMessage::Host(relay::RelayHost {
                    version: "0.5.0".into(),
                    build: "d3f2".into(),
                    env: BTreeMap::from([
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                        ("SHELL".into(), "/bin/bash".into()),
                    ]),
                    shell: "/bin/bash".into(),
                    home: "/home/u".into(),
                    server_dir: "/run/user/1000/brindle".into(),
                    core_pid: 4242,
                    login: Some(relay::LoginEnv::Failed("it took longer than 10 s".into())),
                })),
            ],
        },
        Transcript {
            name: "relay-error",
            protocol: Protocol::Relay,
            about: "A relay that can't reach or start its core says why and ends.",
            steps: vec![Step::Relay(relay::RelayMessage::Error(relay::RelayError {
                message: "can't start the terminal server: no server directory ($HOME is unset); core log /tmp/brindle/core.log".into(),
            }))],
        },
        Transcript {
            name: "holder-spawn-io",
            protocol: Protocol::Holder,
            about: "A new holder: handshake, spawn with meta, I/O, resize, pause and resume, a failed spawn, reparent refused, hangup.",
            steps: vec![
                holder_hello(1),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 1,
                    build: "b1d0".into(),
                    pid: 4243,
                    previous: Previous::None,
                    sessions: Vec::new(),
                })),
                ch(holder::ToHolder::Spawn(holder::Spawn {
                    session: 1,
                    command: Some("/bin/bash".into()),
                    args: vec!["-l".into()],
                    cwd: Some("/home/u".into()),
                    env: BTreeMap::from([("TERM".into(), "xterm-256color".into())]),
                    cols: 80,
                    rows: 24,
                    cell_w: 9,
                    cell_h: 18,
                    meta: meta("kill", "bash -l"),
                })),
                h(holder::ToCore::Spawned(holder::Spawned {
                    session: 1,
                    pid: 5000,
                })),
                h(holder::ToCore::Output(holder::Data {
                    session: 1,
                    bytes: b"$ ".to_vec(),
                })),
                ch(holder::ToHolder::Input(holder::Data {
                    session: 1,
                    bytes: b"echo hi\r".to_vec(),
                })),
                h(holder::ToCore::Output(holder::Data {
                    session: 1,
                    bytes: b"echo hi\r\nhi\r\n$ ".to_vec(),
                })),
                ch(holder::ToHolder::Resize(holder::Resize {
                    session: 1,
                    cols: 120,
                    rows: 40,
                    cell_w: 9,
                    cell_h: 18,
                })),
                ch(holder::ToHolder::Pause(holder::SessionRef { session: 1 })),
                ch(holder::ToHolder::Resume(holder::SessionRef { session: 1 })),
                ch(holder::ToHolder::Spawn(holder::Spawn {
                    session: 2,
                    command: Some("/nonexistent".into()),
                    args: Vec::new(),
                    cwd: None,
                    env: BTreeMap::new(),
                    cols: 80,
                    rows: 24,
                    cell_w: 9,
                    cell_h: 18,
                    meta: meta("detach", "/nonexistent"),
                })),
                h(holder::ToCore::SpawnFailed(holder::SpawnFailed {
                    session: 2,
                    message: "cannot run /nonexistent: No such file or directory (os error 2)"
                        .into(),
                })),
                ch(holder::ToHolder::Reparent(holder::Reparent {
                    session: 1,
                    hwnd: 0x0003_04a2,
                })),
                h(holder::ToCore::Error(holder::ErrorMessage {
                    session: Some(1),
                    message: "unsupported".into(),
                })),
                ch(holder::ToHolder::Input(holder::Data {
                    session: 1,
                    bytes: b"exit 3\r".to_vec(),
                })),
                h(holder::ToCore::Exited(holder::Exited {
                    session: 1,
                    code: Some(3),
                })),
                ch(holder::ToHolder::Hangup(holder::SessionRef { session: 3 })),
                h(holder::ToCore::Exited(holder::Exited {
                    session: 3,
                    code: None,
                })),
            ],
        },
        Transcript {
            name: "holder-checkpoint",
            protocol: Protocol::Holder,
            about: "A core checkpoints its session in chunks and steps down with a handover.",
            steps: [
                vec![
                    holder_hello(1),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 1,
                        build: "b1d0".into(),
                        pid: 4243,
                        previous: Previous::None,
                        sessions: Vec::new(),
                    })),
                ],
                checkpoint_to_holder(1, CHECKPOINT, 16, 4096),
                vec![ch(holder::ToHolder::Goodbye(holder::Goodbye {
                    handover: true,
                }))],
            ]
            .concat(),
        },
        Transcript {
            name: "holder-adopt",
            protocol: Protocol::Holder,
            about: "A newer core adopts an older holder: the held sessions' checkpoints and tails, then drain.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 1,
                        core_build: "c2e1".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 1,
                        build: "b1d0".into(),
                        pid: 4243,
                        previous: Previous::Handover,
                        sessions: vec![
                            holder::HeldSession {
                                session: 1,
                                pid: 5000,
                                cols: 120,
                                rows: 40,
                                exit: None,
                                meta: meta("kill", "bash -l"),
                                truncated: false,
                                mode: holder::SpawnMode::Pty,
                            },
                            holder::HeldSession {
                                session: 4,
                                pid: 5004,
                                cols: 80,
                                rows: 24,
                                exit: Some(holder::ExitStatus { code: Some(0) }),
                                meta: meta("detach", "make"),
                                truncated: true,
                                mode: holder::SpawnMode::Pty,
                            },
                        ],
                    })),
                ],
                adopted(1, CHECKPOINT, b"make test\r\n", 16),
                adopted(4, b"", b"...last bytes of a long build\r\n", 16),
                vec![
                    ch(holder::ToHolder::Drain(holder::Drain {})),
                    ch(holder::ToHolder::Input(holder::Data {
                        session: 1,
                        bytes: b"\x03".to_vec(),
                    })),
                    h(holder::ToCore::Output(holder::Data {
                        session: 1,
                        bytes: b"^C\r\n$ ".to_vec(),
                    })),
                ],
            ]
            .concat(),
        },
        Transcript {
            name: "client-session-keys",
            protocol: Protocol::Client,
            about: "Fields added within protocol 1: a spawn's profile, a session's key, and the key, title, start time and profile in a list.",
            steps: vec![
                hello(TOKEN),
                welcome(),
                c(client::ToCore::Spawn(client::Spawn {
                    profile: Some("Shell".into()),
                    ..spawn_message(1, "/bin/bash", Policy::Detach)
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 7,
                    pid: 5000,
                    key: KEY.into(),
                })),
                c(client::ToCore::Detach(client::Detach {
                        session: 7,
                        layout: None,
                    })),
                c(client::ToCore::List(client::Request { req: 2 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 2,
                    sessions: vec![client::SessionInfo {
                        session: 7,
                        pid: 5000,
                        attached: false,
                        command: "/bin/bash -l".into(),
                        cwd: Some("/home/u".into()),
                        policy: Policy::Detach,
                        cols: 80,
                        rows: 24,
                        key: KEY.into(),
                        title: "vim notes.md".into(),
                        started: 1_794_000_000,
                        profile: Some("Shell".into()),
                        ..Default::default()
                    }],
                })),
                c(client::ToCore::Attach(client::Attach {
                    req: 3,
                    session: 7,
                    cols: 100,
                    rows: 30,
                    page: None,
                })),
            ]
            .into_iter()
            .chain(replay(Some(3), 7, 5000, &[&b"\x1bc"[..], b"vim"]))
            .collect(),
        },
        Transcript {
            name: "holder-set-meta-layout",
            protocol: Protocol::Holder,
            about: "H1 version 2: a detach's layout is stored in the session's meta, and an attach's SET_META drops it.",
            steps: vec![
                ch(holder::ToHolder::Hello(holder::Hello {
                    min: 1,
                    max: 2,
                    core_build: "b1d0".into(),
                    instance: 1,
                })),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 2,
                    build: "b1d0".into(),
                    pid: 4243,
                    previous: Previous::None,
                    sessions: Vec::new(),
                })),
                ch(holder::ToHolder::SetMeta(holder::SetMeta {
                    session: 1,
                    meta: holder::SessionMeta {
                        key: KEY.into(),
                        layout: Some(json!({"v": 1, "zones": {"active": true, "key": KEY}})),
                        policy: Policy::Detach,
                        profile: Some("Shell".into()),
                        scrollback: 10000,
                        started: 1_794_000_000,
                        ..Default::default()
                    }
                    .to_value(),
                })),
                ch(holder::ToHolder::SetMeta(holder::SetMeta {
                    session: 1,
                    meta: holder::SessionMeta {
                        key: KEY.into(),
                        owner: "b".into(),
                        policy: Policy::Detach,
                        profile: Some("Shell".into()),
                        scrollback: 10000,
                        started: 1_794_000_000,
                        ..Default::default()
                    }
                    .to_value(),
                })),
            ],
        },
        Transcript {
            name: "holder-set-meta",
            protocol: Protocol::Holder,
            about: "H1 version 2: the core replaces a session's stored meta, and the next core gets it.",
            steps: vec![
                ch(holder::ToHolder::Hello(holder::Hello {
                    min: 1,
                    max: 2,
                    core_build: "b1d0".into(),
                    instance: 1,
                })),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 2,
                    build: "b1d0".into(),
                    pid: 4243,
                    previous: Previous::None,
                    sessions: Vec::new(),
                })),
                ch(holder::ToHolder::SetMeta(holder::SetMeta {
                    session: 1,
                    meta: json!({
                        "command": "bash -l",
                        "cwd": "/home/u",
                        "key": KEY,
                        "owner": "",
                        "policy": "detach",
                        "profile": "Shell",
                        "scrollback": 10000,
                        "started": 1_794_000_000u64,
                    }),
                })),
            ],
        },
        Transcript {
            name: "client-session-lost",
            protocol: Protocol::Client,
            about: "A session the server lost (its holder ended) ends with an EXIT that says why and has no code.",
            steps: vec![
                hello(TOKEN),
                welcome(),
                spawn(1, "/bin/bash", Policy::Detach),
                spawned(1, 1, 5000),
                output(1, b"$ "),
                s(client::ToClient::Exit(client::Exit {
                    session: 1,
                    code: None,
                    lost: Some("its holder ended".into()),
                })),
            ],
        },
        Transcript {
            name: "holder-adopt-after-crash",
            protocol: Protocol::Holder,
            about: "A core adopts a holder whose last core crashed: one session still running and one a signal ended, each with its checkpoint and tail.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 2,
                        core_build: "b1d0".into(),
                        instance: 3,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 2,
                        build: "b1d0".into(),
                        pid: 4243,
                        previous: Previous::Crash,
                        sessions: vec![
                            holder::HeldSession {
                                session: 1,
                                pid: 5000,
                                cols: 80,
                                rows: 24,
                                exit: None,
                                meta: meta("detach", "bash -l"),
                                truncated: false,
                                mode: holder::SpawnMode::Pty,
                            },
                            holder::HeldSession {
                                session: 2,
                                pid: 5002,
                                cols: 80,
                                rows: 24,
                                exit: Some(holder::ExitStatus { code: None }),
                                meta: meta("kill", "sleep 1000"),
                                truncated: false,
                                mode: holder::SpawnMode::Pty,
                            },
                        ],
                    })),
                ],
                adopted(1, CHECKPOINT, b"ls\r\nnotes.md\r\n$ ", 16),
                adopted(2, b"\x1bc$ sleep 1000\r\n", b"", 16),
            ]
            .concat(),
        },
    ]
    .into_iter()
    .chain(agent_transcripts())
    .chain(paging_transcripts())
    .chain(session_list_transcripts())
    .chain(options_transcripts())
    .chain(attachment_transcripts())
    .chain(client_terminal_transcripts())
    .chain(file_search_transcripts())
    .chain(directory_transcripts())
    .chain(required_directory_transcripts())
    .chain(title_transcripts())
    .chain(plan_transcripts())
    .chain(air_transcripts())
    .chain(clear_transcripts())
    .chain(send_now_transcripts())
    .chain(remote_control_transcripts())
    .chain(rules_transcripts())
    .chain([paced_transcript(), small_pictures_transcript()])
    .chain(reply_transcripts())
    .chain(usage_transcripts())
    .chain(billing_transcripts())
    .chain(quota_transcripts())
    .chain(agy_quota_transcripts())
    .chain(git_transcripts())
    .chain(manage_transcripts())
    .chain(background_transcripts())
    .chain(shared_process_transcripts())
    .chain(tool_transcripts())
    .collect()
}

/// Added by `agents-mcp-server` (its design decisions 5 and 15): the tool
/// protocol of Brindle's MCP server, and within protocol 4 `tools` on
/// `SPAWN_AGENT` and `AGENT_RESTART`.
fn tool_transcripts() -> Vec<Transcript> {
    let token = |digit: char| tools::ToolToken::parse(&digit.to_string().repeat(32)).expect("a token");
    let hello = |token: tools::ToolToken| {
        Step::Tool(tools::ToolToCore::Hello(tools::ToolHello { min: 1, max: 1, token, build: "d3f2".into() }))
    };
    let welcome = || Step::CoreToTool(tools::CoreToTool::Welcome(tools::ToolWelcome { version: 1 }));
    let send = |call: u64, files: &[&str], caption: Option<&str>| {
        let files = files.iter().map(|path| (*path).to_owned()).collect();
        let send = tools::ToolSend::new(call, files, caption.map(str::to_owned)).expect("a send");
        Step::Tool(tools::ToolToCore::Send(send))
    };
    let sent = |files: &[tools::FileAnswer]| {
        Step::CoreToTool(tools::CoreToTool::Sent(tools::ToolSent::new(files.to_vec()).expect("an answer")))
    };
    let refused = |message: &str| Step::CoreToTool(tools::CoreToTool::error(message));
    vec![
        Transcript {
            name: "tools-send",
            protocol: Protocol::Tool,
            about: "Connections of one MCP server, one after another: it says it is there; it sends two files with a caption; then four of which three can't be shown, and that call again after its answer was lost.",
            steps: vec![
                hello(token('a')),
                welcome(),
                hello(token('a')),
                welcome(),
                send(81_985_529_216_486_895, &["/home/u/out/a.png", "~/out/b \"2\".png"], Some("Before and after")),
                sent(&[tools::FileAnswer::Shown, tools::FileAnswer::Shown]),
                hello(token('a')),
                welcome(),
                send(7, &["chart.png", "gone.png", "\\\\host\\share\\a.png", "/slow/a.png"], None),
                hello(token('a')),
                welcome(),
                send(7, &["chart.png", "gone.png", "\\\\host\\share\\a.png", "/slow/a.png"], None),
                sent(&[
                    tools::FileAnswer::Shown,
                    tools::FileAnswer::NotFound,
                    tools::FileAnswer::Network,
                    tools::FileAnswer::TooSlow,
                ]),
            ],
        },
        Transcript {
            name: "tools-send-hidden",
            protocol: Protocol::Tool,
            about: "A call for one file whose name holds a zero-width space: the answer says so, and not whether the file is there.",
            steps: vec![
                hello(token('a')),
                welcome(),
                send(9, &["/p/a\u{200b}.png"], None),
                sent(&[tools::FileAnswer::Hidden]),
            ],
        },
        // `agents-sent-files`, its design decision 6.
        Transcript {
            name: "tools-send-links",
            protocol: Protocol::Tool,
            about: "A call for seven images, of which one is shown as a picture and the others as links, each for a reason of its own.",
            steps: vec![
                hello(token('a')),
                welcome(),
                send(10, &["/p/a.png", "/p/b.png", "/p/c.png", "/p/d.png", "/p/e.png", "/p/f.png", "/p/g.png"], None),
                sent(&[
                    tools::FileAnswer::Shown,
                    tools::FileAnswer::LinkTooLarge,
                    tools::FileAnswer::LinkPixels,
                    tools::FileAnswer::LinkNoSize,
                    tools::FileAnswer::LinkNoRoom,
                    tools::FileAnswer::LinkTooSlow,
                    tools::FileAnswer::LinkFailed,
                ]),
            ],
        },
        Transcript {
            name: "tools-refused",
            protocol: Protocol::Tool,
            about: "Refusals: a token that names no current conversation, a hello offering no version the core speaks, a call past the rate, and a message that doesn't read.",
            steps: vec![
                hello(token('b')),
                refused("Brindle no longer has this conversation"),
                Step::Tool(tools::ToolToCore::Hello(tools::ToolHello {
                    min: 2,
                    max: 3,
                    token: token('a'),
                    build: "ffff".into(),
                })),
                refused("no common protocol version: offered 2–3, supported 1"),
                hello(token('a')),
                welcome(),
                send(8, &["/home/u/out/a.png"], None),
                refused("too many files were sent in the last 10 minutes; try again later"),
                refused("bad TOOL_SEND"),
            ],
        },
        Transcript {
            name: "client-agent-tools",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN_AGENT and AGENT_RESTART with tools: a session whose agent is given Brindle's MCP server sends a file, and is continued with the server once its agent has exited.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/src".into()),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    tools: true,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume"), ready()]),
                transcript(
                    1,
                    vec![json!({"event": "added", "id": 1, "entry": {"type": "sent", "files": {"state": "looked", "files": [
                        {"name": "a.png", "path": "out/a.png", "state": "there",
                         "original": {"path": "/home/u/src/out/a.png", "bytes": 2048, "modified": 1_766_448_000_000_000_000_i64}}]}}})],
                ),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "code": 1, "stderr": ""}})],
                ),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 2,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    tools: true,
                    ..Default::default()
                })),
                ok(2),
                transcript(1, vec![ready()]),
            ],
        },
        sent_files_transcript(),
    ]
}

/// Added by `agents-sent-files`, within protocol 4 (its design decision 5):
/// what a sent-files entry says of its copies, and a read of either store.
fn sent_files_transcript() -> Transcript {
    let store = "20261222-00ab34cd56ef7890";
    let there = |name: &str, bytes: u64, copy: Value| {
        json!({"name": name, "path": format!("out/{name}"), "state": "there",
            "original": {"path": format!("/home/u/src/out/{name}"), "bytes": bytes, "modified": 1_766_448_000_000_000_000_i64},
            "copy": copy})
    };
    let png = b"\x89PNG\r\n\x1a\n";
    Transcript {
        name: "client-agent-sent-files",
        protocol: Protocol::Client4,
        about: "Protocol 4 with copies of sent files: an entry with a picture, a file, and one too large to keep; the picture read back in two pieces beside a read of the prompt attachment of the same number, and a copy that is no longer kept.",
        steps: vec![
            hello_4(TOKEN),
            welcome_4(),
            c(client::ToCore::SpawnAgent(client::SpawnAgent {
                req: 1,
                command: "fake-acp-agent".into(),
                cwd: Some("/home/u/src".into()),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                tools: true,
                ..Default::default()
            })),
            spawned(1, 1, 5000),
            transcript(1, vec![conversation("resume"), ready()]),
            transcript(
                1,
                vec![json!({"event": "added", "id": 1, "entry": {"type": "sent", "files": {"state": "looked", "files": [
                    there("a.png", 8, json!({"state": "kept", "store": store, "id": 1,
                        "picture": {"kind": "png", "width": 640, "height": 480}})),
                    there("report.pdf", 9, json!({"state": "kept", "store": store, "id": 2})),
                    there("big.bin", 2_147_483_648, json!({"state": "not_kept", "why": "too_large"}))]}}})],
            ),
            read_of(client::KeptStore::Sent, 2, 1, 1, 0),
            piece(2, 1, 1, 0, png.len(), &png[..5]),
            read_of(client::KeptStore::Sent, 3, 1, 1, 5),
            piece(3, 1, 1, 5, png.len(), &png[5..]),
            read(4, 1, 1, 0),
            error(Some(4), Some(1), "session 1: the session keeps no attachment 1"),
            read_of(client::KeptStore::Sent, 5, 1, 2, 0),
            error(Some(5), Some(1), "session 1: sent file 2 is no longer kept"),
        ],
    }
}

/// Added by `agents-shared-process`, within protocol 4 before it shipped
/// (its design decision 15): `alone` on `SPAWN_AGENT` and `AGENT_RESTART`.
fn shared_process_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-spawn-agent-alone",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN_AGENT with alone: the first session joins or starts a shared agent process, and a second of the same profile asking to run alone starts an agent process of its own, with its own pid.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/src".into()),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 2,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/src".into()),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    alone: true,
                    ..Default::default()
                })),
                spawned(2, 2, 5001),
            ],
        },
        Transcript {
            name: "client-agent-restart-alone",
            protocol: Protocol::Client4,
            about: "Protocol 4 AGENT_RESTART with alone: a session started alone whose agent exited is continued in a new agent process of its own.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/src".into()),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    alone: true,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume"), ready()]),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "code": 1, "stderr": ""}})],
                ),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 2,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    args: Vec::new(),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    terminals: false,
                    suggestions: client::Suggestions::On,
                    alone: true,
                    billing: client::BillingSetting::Auto,
                    tools: false,
                })),
                ok(2),
                transcript(1, vec![ready()]),
            ],
        },
        Transcript {
            name: "holder-spawn-record",
            protocol: Protocol::Holder,
            about: "H1 version 3 records (agents-shared-process decision 3): an agent process as a pipe session whose meta says so, and two members' records with no program; a record takes a checkpoint and its meta, refuses input, a resize, a pause and a resume, and a hang-up forgets it with an exit of no code; a record with an id in use is refused.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 1,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::None,
                        sessions: Vec::new(),
                    })),
                    ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                        session: 1,
                        command: "fake-acp-agent".into(),
                        args: vec!["--script".into(), "/home/u/turn.script".into()],
                        cwd: Some("/home/u/src".into()),
                        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                        meta: process_meta(),
                    })),
                    h(holder::ToCore::Spawned(holder::Spawned {
                        session: 1,
                        pid: 5000,
                    })),
                    ch(holder::ToHolder::SpawnRecord(holder::SpawnRecord {
                        session: 2,
                        meta: member_meta("m2"),
                    })),
                    ch(holder::ToHolder::SpawnRecord(holder::SpawnRecord {
                        session: 3,
                        meta: member_meta("m3"),
                    })),
                ],
                checkpoint_to_holder(2, b"BACP member", 16, 0),
                vec![
                    ch(holder::ToHolder::SetMeta(holder::SetMeta {
                        session: 2,
                        meta: member_meta("m2"),
                    })),
                    ch(holder::ToHolder::Input(holder::Data {
                        session: 2,
                        bytes: b"{}\n".to_vec(),
                    })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "session 2 is a record and has no program".into(),
                    })),
                    ch(holder::ToHolder::Resize(holder::Resize {
                        session: 2,
                        cols: 80,
                        rows: 24,
                        cell_w: 9,
                        cell_h: 18,
                    })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "session 2 is a record and has no program".into(),
                    })),
                    ch(holder::ToHolder::Pause(holder::SessionRef { session: 2 })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "session 2 is a record and has no program".into(),
                    })),
                    ch(holder::ToHolder::Resume(holder::SessionRef { session: 2 })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "session 2 is a record and has no program".into(),
                    })),
                    ch(holder::ToHolder::Hangup(holder::SessionRef { session: 3 })),
                    h(holder::ToCore::Exited(holder::Exited {
                        session: 3,
                        code: None,
                    })),
                    ch(holder::ToHolder::SpawnRecord(holder::SpawnRecord {
                        session: 1,
                        meta: member_meta("m4"),
                    })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(1),
                        message: "session 1 already exists".into(),
                    })),
                ],
            ]
            .concat(),
        },
        Transcript {
            name: "holder-record-adopt",
            protocol: Protocol::Holder,
            about: "H1 version 3: a core adopts a holder with an agent process and a member's record, listed with mode record and no pid; the record's checkpoint follows, with an empty tail.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::Crash,
                        sessions: vec![
                            holder::HeldSession {
                                session: 1,
                                pid: 5000,
                                cols: 0,
                                rows: 0,
                                exit: None,
                                meta: process_meta(),
                                truncated: false,
                                mode: holder::SpawnMode::Pipes,
                            },
                            holder::HeldSession {
                                session: 2,
                                pid: 0,
                                cols: 0,
                                rows: 0,
                                exit: None,
                                meta: member_meta("m2"),
                                truncated: false,
                                mode: holder::SpawnMode::Record,
                            },
                        ],
                    })),
                ],
                adopted(
                    1,
                    b"BACN connection",
                    b"{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{}}\n",
                    16,
                ),
                adopted(2, b"BACP member", b"", 16),
            ]
            .concat(),
        },
        Transcript {
            name: "holder-record-draining",
            protocol: Protocol::Holder,
            about: "H1 version 3: a draining holder refuses a program's spawn and still takes a member's record, so a fork joins an agent process on a holder of an older build.",
            steps: vec![
                ch(holder::ToHolder::Hello(holder::Hello {
                    min: 1,
                    max: 3,
                    core_build: "f5b4".into(),
                    instance: 3,
                })),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 3,
                    build: "e4a3".into(),
                    pid: 4243,
                    previous: Previous::Handover,
                    sessions: Vec::new(),
                })),
                ch(holder::ToHolder::Drain(holder::Drain {})),
                ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                    session: 4,
                    command: "fake-acp-agent".into(),
                    args: Vec::new(),
                    cwd: None,
                    env: BTreeMap::new(),
                    meta: process_meta(),
                })),
                h(holder::ToCore::SpawnFailed(holder::SpawnFailed {
                    session: 4,
                    message: "the holder is draining and takes no new sessions".into(),
                })),
                ch(holder::ToHolder::SpawnRecord(holder::SpawnRecord {
                    session: 5,
                    meta: member_meta("m5"),
                })),
            ],
        },
    ]
}

/// An agent process's meta (`agents-shared-process` decision 3): a
/// `detach` pipe session with no owner, which says it is the process.
fn process_meta() -> serde_json::Value {
    json!({
        "command": AGENT,
        "cwd": "/home/u/src",
        "key": "p1",
        "owner": "",
        "policy": "detach",
        "profile": "Agent",
        "scrollback": 0,
        "share": {"kind": "process"},
        "started": 1_794_000_000,
    })
}

/// A member's record meta, key `key`, naming the process `p1`.
fn member_meta(key: &str) -> serde_json::Value {
    json!({
        "command": AGENT,
        "cwd": "/home/u/src",
        "key": key,
        "owner": TOKEN,
        "policy": "kill",
        "profile": "Agent",
        "scrollback": 0,
        "share": {"kind": "member", "process": "p1"},
        "started": 1_794_000_000,
    })
}

fn usage(req: u64, since: Option<u32>) -> Step {
    c(client::ToCore::Usage(client::Usage { req, since, ..Default::default() }))
}

/// A protocol 4 `WELCOME` from a core that keeps a usage ledger.
fn welcome_4_usage() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: true,
        usage: true,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

const CLAUDE_AGENT: &str = "@agentclientprotocol/claude-agent-acp";

/// Added by `agents-usage-ledger`, within protocol 4 before it shipped
/// (its design decision 11).
fn usage_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-usage",
            protocol: Protocol::Client4,
            about: "Protocol 4 usage: a core that keeps a ledger says so in its WELCOME; USAGE since a UTC day is answered with rows by profile, agent and model (absent figures left out, a cost per currency), the agents' limits as reported, the rows past the bound summed in more, a ledger kept aside and a save that failed; USAGE for all time on an empty ledger.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_usage(),
                usage(1, Some(20_430)),
                s(client::ToClient::UsageLedger(client::UsageLedger {
                    req: 1,
                    rows: vec![
                        // No profile and an agent that sent no name sort
                        // first.
                        client::UsageRow {
                            profile: None,
                            agent: String::new(),
                            title: None,
                            model: None,
                            figures: client::UsageFigures {
                                turns: Some(1),
                                cost: BTreeMap::from([("EUR".into(), 2_500_000), ("USD".into(), 1_000_000)]),
                                ..Default::default()
                            },
                        },
                        client::UsageRow {
                            profile: Some("Claude".into()),
                            agent: CLAUDE_AGENT.into(),
                            title: Some("Claude Agent".into()),
                            model: Some("claude-haiku-5-5".into()),
                            figures: client::UsageFigures {
                                input: Some(1195),
                                output: Some(12),
                                ..Default::default()
                            },
                        },
                        client::UsageRow {
                            profile: Some("Claude".into()),
                            agent: CLAUDE_AGENT.into(),
                            title: Some("Claude Agent".into()),
                            model: Some("claude-sonnet-5-5".into()),
                            figures: client::UsageFigures {
                                input: Some(1200),
                                output: Some(80),
                                cache_read: Some(14_007),
                                cache_write: Some(2210),
                                requests: Some(3),
                                turns: Some(2),
                                cost: BTreeMap::from([("USD".into(), 14_000_000)]),
                                ..Default::default()
                            },
                        },
                        client::UsageRow {
                            profile: Some("Copilot".into()),
                            agent: "Copilot".into(),
                            title: None,
                            model: Some("gpt-5.4".into()),
                            figures: client::UsageFigures {
                                input: Some(16_661),
                                thinking: Some(0),
                                turns: Some(1),
                                credits_nano: Some(1_250_000_000),
                                premium_milli: Some(1000),
                                ..Default::default()
                            },
                        },
                    ],
                    limits: vec![
                        client::UsageLimits {
                            profile: Some("Claude".into()),
                            agent: CLAUDE_AGENT.into(),
                            source: "claude".into(),
                            reported_at: 1_765_000_000,
                            value: sorted(json!({
                                "rateLimitType": "five_hour",
                                "resetsAt": 1_765_010_000,
                                "status": "allowed",
                                "utilization": 0.42,
                            })),
                            failed: None,
                        },
                        client::UsageLimits {
                            profile: Some("Codex".into()),
                            agent: "codex-acp".into(),
                            source: "codex".into(),
                            reported_at: 1_765_000_300,
                            value: sorted(json!({
                                "credits": {"balance": "12.5", "has_credits": true},
                                "primary": {"resets_at": 1_765_018_000, "used_percent": 7.0, "window_minutes": 300},
                            })),
                            failed: None,
                        },
                    ],
                    conversations: 4,
                    more: Some(Box::new(client::UsageMore {
                        rows: 1,
                        figures: client::UsageFigures { turns: Some(5), ..Default::default() },
                    })),
                    kept_aside: Some("usage-ledger-9c3e5a17.unread-1764900000.json".into()),
                    unsaved: Some("No space left on device (os error 28)".into()),
                    ..Default::default()
                })),
                usage(2, None),
                s(client::ToClient::UsageLedger(client::UsageLedger { req: 2, ..Default::default() })),
            ],
        },
        Transcript {
            name: "client-usage-no-ledger",
            protocol: Protocol::Client4,
            about: "Protocol 4 usage on a host with no folder for a ledger: USAGE is refused with an ERROR naming why.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_usage(),
                usage(1, Some(20_424)),
                error(Some(1), None, "this host keeps no usage ledger: it has no home directory"),
            ],
        },
        Transcript {
            name: "client-usage-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending USAGE is refused, and a protocol 3 WELCOME offers no usage ledger.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                usage(2, None),
                error(Some(2), None, "USAGE needs client protocol 4"),
            ],
        },
    ]
}

/// Added by `agents-billing-plan` (its design decision 8), amending the
/// released protocol 4 in place by the user's rule.
fn billing_transcripts() -> Vec<Transcript> {
    let usd = |nano: u64| BTreeMap::from([("USD".to_owned(), nano)]);
    let spawn = |req, billing| {
        c(client::ToCore::SpawnAgent(client::SpawnAgent {
            req,
            command: "fake-acp-agent".into(),
            cwd: Some("/home/u/src".into()),
            policy: Policy::Detach,
            profile: Some("Agent".into()),
            billing,
            ..Default::default()
        }))
    };
    let conversations = |req, since, until| {
        c(client::ToCore::Usage(client::Usage { req, since, until, conversations: true }))
    };
    vec![
        Transcript {
            name: "client-usage-until",
            protocol: Protocol::Client4,
            about: "Protocol 4 usage for a span: USAGE from UTC day 20758 to 20787, both included, answered with that span's rows alone and no list, since none was asked for.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_usage(),
                c(client::ToCore::Usage(client::Usage { req: 1, since: Some(20_758), until: Some(20_787), ..Default::default() })),
                s(client::ToClient::UsageLedger(client::UsageLedger {
                    req: 1,
                    rows: vec![client::UsageRow {
                        profile: Some("Claude".into()),
                        agent: CLAUDE_AGENT.into(),
                        figures: client::UsageFigures { turns: Some(3), billed: usd(250_000_000), ..Default::default() },
                        ..Default::default()
                    }],
                    conversations: 1,
                    ..Default::default()
                })),
            ],
        },
        Transcript {
            name: "client-usage-conversations",
            protocol: Protocol::Client4,
            about: "Protocol 4 usage with conversations: the ones last active in the span, newest first, each with its whole totals, one with no title, profile, or model; then a span with none, whose list is there and empty.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_usage(),
                conversations(1, Some(20_788), None),
                s(client::ToClient::UsageLedger(client::UsageLedger {
                    req: 1,
                    conversations: 2,
                    listed: Some(vec![
                        client::UsageConversation {
                            agent: CLAUDE_AGENT.into(),
                            title: Some("Fix the parser".into()),
                            session: "sess-4f1c".into(),
                            profile: Some("Claude".into()),
                            model: Some("claude-sonnet-5-5".into()),
                            first_day: 20_780,
                            last_day: 20_805,
                            figures: client::UsageFigures {
                                input: Some(1200),
                                output: Some(80),
                                turns: Some(2),
                                billed: usd(420_000_000),
                                ..Default::default()
                            },
                        },
                        client::UsageConversation {
                            agent: String::new(),
                            title: None,
                            session: "s1".into(),
                            profile: None,
                            model: None,
                            first_day: 20_804,
                            last_day: 20_804,
                            figures: client::UsageFigures { subscription: usd(100_000_000), ..Default::default() },
                        },
                    ]),
                    ..Default::default()
                })),
                conversations(2, Some(20_758), Some(20_787)),
                s(client::ToClient::UsageLedger(client::UsageLedger { req: 2, listed: Some(Vec::new()), ..Default::default() })),
            ],
        },
        Transcript {
            name: "client-usage-ledger-billing",
            protocol: Protocol::Client4,
            about: "Protocol 4 usage by how it was paid for: a row with a billed, a subscription and an unknown cost, never summed; a conversation listed with 10 more left out; and each profile's plan as last reported, one of them with neither a label nor a plan.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_usage(),
                conversations(1, None, None),
                s(client::ToClient::UsageLedger(client::UsageLedger {
                    req: 1,
                    rows: vec![client::UsageRow {
                        profile: Some("Claude".into()),
                        agent: CLAUDE_AGENT.into(),
                        title: Some("Claude Agent".into()),
                        model: Some("claude-sonnet-5-5".into()),
                        figures: client::UsageFigures {
                            output: Some(80),
                            cost: usd(50_000_000),
                            billed: BTreeMap::from([("EUR".into(), 200_000_000), ("USD".into(), 420_000_000)]),
                            subscription: usd(1_100_000_000),
                            ..Default::default()
                        },
                    }],
                    conversations: 11,
                    listed: Some(vec![client::UsageConversation {
                        agent: CLAUDE_AGENT.into(),
                        title: Some("Fix the parser".into()),
                        session: "sess-4f1c".into(),
                        profile: Some("Claude".into()),
                        model: Some("claude-sonnet-5-5".into()),
                        first_day: 20_805,
                        last_day: 20_805,
                        figures: client::UsageFigures {
                            billed: usd(150_000_000),
                            subscription: usd(100_000_000),
                            ..Default::default()
                        },
                    }]),
                    more_conversations: 10,
                    plans: vec![
                        client::UsagePlan {
                            profile: None,
                            agent: "fake".into(),
                            billing: client::UsageBilling::Unknown,
                            label: None,
                            plan: None,
                            reported_at: 1_797_570_000,
                        },
                        client::UsagePlan {
                            profile: Some("Claude".into()),
                            agent: CLAUDE_AGENT.into(),
                            billing: client::UsageBilling::Subscription,
                            label: Some("Claude Max".into()),
                            plan: Some("max".into()),
                            reported_at: 1_797_570_018,
                        },
                        client::UsagePlan {
                            profile: Some("Claude API".into()),
                            agent: CLAUDE_AGENT.into(),
                            billing: client::UsageBilling::Billed,
                            label: Some("Anthropic API key".into()),
                            plan: None,
                            reported_at: 1_797_570_100,
                        },
                    ],
                    ..Default::default()
                })),
            ],
        },
        Transcript {
            name: "client-spawn-agent-billing",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN_AGENT with billing: a profile that says its agent is billed per use, and one that says it runs under a subscription.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn(1, client::BillingSetting::Api),
                spawned(1, 1, 5000),
                spawn(2, client::BillingSetting::Subscription),
                spawned(2, 2, 5001),
            ],
        },
        Transcript {
            name: "client-agent-restart-billing",
            protocol: Protocol::Client4,
            about: "Protocol 4 AGENT_RESTART with billing: a session whose agent exited is continued with its profile now saying the agent is billed per use.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn(1, client::BillingSetting::Auto),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume"), ready()]),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "code": 1, "stderr": ""}})],
                ),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 2,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    billing: client::BillingSetting::Api,
                    ..Default::default()
                })),
                ok(2),
                transcript(1, vec![ready()]),
            ],
        },
    ]
}

/// A protocol 4 `WELCOME` from a core that keeps a usage ledger and takes
/// `QUOTA_READ` (`agents-quota-status`).
fn welcome_4_quota() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.7.0".into(),
        core_build: "b51c".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: true,
        usage: true,
        manage: true,
        background: true,
        quota: true,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn quota_read(req: u64) -> Step {
    c(client::ToCore::QuotaRead(client::QuotaRead { req, ..Default::default() }))
}

/// Claude's quota snapshot as the ledger keeps it (`QuotaSnapshot`'s
/// JSON): its plan's two windows and the extra usage its organization
/// turned off.
fn claude_quota_value() -> serde_json::Value {
    sorted(json!({
        "source": "acp",
        "observed_at": 1_797_577_800,
        "pools": [
            {
                "id": "plan",
                "label": "Plan usage",
                "url": "https://claude.ai/settings/usage",
                "meters": [
                    {"id": "five_hour", "label": "5-hour limit", "window": "PT5H", "share": 106, "resets_at": 1_797_588_000},
                    {"id": "seven_day", "label": "Weekly limit", "window": "P7D", "share": 14, "resets_at": 1_798_000_000},
                ],
            },
            {"id": "extra_usage", "label": "Extra usage", "description": "Disabled by your organization", "state": "unavailable"},
        ],
    }))
}

/// Codex's quota snapshot as the ledger keeps it: its 30-day window and
/// its exhausted credits.
fn codex_quota_value() -> serde_json::Value {
    sorted(json!({
        "source": "acp",
        "observed_at": 1_797_578_100,
        "pools": [
            {
                "id": "codex",
                "meters": [
                    {"id": "primary", "label": "30d limit", "window": "P30D", "share": 170, "resets_at": 1_798_167_105},
                ],
            },
            {"id": "credits", "label": "Credits", "state": "exhausted"},
        ],
    }))
}

/// A protocol 4 `WELCOME` from a core that reads git state
/// (`agents-git-status`).
fn welcome_4_git() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.7.0".into(),
        core_build: "c7d2".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: true,
        usage: true,
        manage: true,
        background: true,
        quota: true,
        git: true,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

/// [`welcome_4_git`] from a core that says its home directory
/// (`agents-remote-home-paths`).
fn welcome_4_home(home: &str) -> Step {
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_git() else { unreachable!("a WELCOME") };
    s(client::ToClient::Welcome(client::Welcome { home: Some(home.into()), ..welcome }))
}

fn git_status(req: u64, dir: &str) -> Step {
    c(client::ToCore::GitStatus(client::GitStatus { req, dir: dir.into(), command: None }))
}

/// `GIT_STATUS` naming the command its reads run.
fn git_status_running(req: u64, dir: &str, command: &[&str]) -> Step {
    let command = Some(command.iter().map(|word| word.to_string()).collect());
    c(client::ToCore::GitStatus(client::GitStatus { req, dir: dir.into(), command }))
}

fn git(req: Option<u64>, dir: &str, state: client::GitState) -> Step {
    s(client::ToClient::Git(client::Git { req, dir: dir.into(), state }))
}

/// `repo` as the state of a directory in a repository.
fn repo_state(repo: client::GitRepo) -> client::GitState {
    client::GitState::Repo(Box::new(repo))
}

/// A repository on `head` at commit `a1b2c3d…`, read whole, with nothing
/// changed and no upstream, at its top level `top`.
fn git_repo(head: client::Head, top: &str) -> client::GitRepo {
    client::GitRepo {
        head,
        oid: Some("a1b2c3d4e5f60718293a4b5c6d7e8f9012345678".into()),
        upstream: None,
        worktree: None,
        top: Some(top.into()),
        prefix: Some(String::new()),
        staged: 0,
        unstaged: 0,
        conflicted: 0,
        untracked: Some(0),
        changed: 0,
        lines: None,
        partial: false,
    }
}

fn branch(name: &str) -> client::Head {
    client::Head::Branch { name: name.into() }
}

/// Added by `agents-git-status`, within protocol 4 (its design decision 4,
/// the user's decision to amend it in place).
fn git_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-welcome-git",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a core that reads git state says so with git in its WELCOME.",
            steps: vec![hello_4(TOKEN), welcome_4_git()],
        },
        Transcript {
            name: "client-git-status",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: GIT_STATUS of a clean checkout at its top level is answered with GIT carrying its req; a relative path is refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status(1, "/srv/app"),
                git(Some(1), "/srv/app", repo_state(git_repo(branch("main"), "/srv/app"))),
                git_status(2, "src/app"),
                error(Some(2), None, "src/app isn't an absolute path"),
            ],
        },
        Transcript {
            name: "client-git-repo",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a subdirectory of a linked worktree on a branch with its upstream, every count, lines and top level; then the worktree's top level detached.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status(1, "/srv/app-wt/src/lib"),
                git(
                    Some(1),
                    "/srv/app-wt/src/lib",
                    repo_state(client::GitRepo {
                        upstream: Some(client::Upstream { name: "origin/fix".into(), ahead: 1, behind: 2, gone: false }),
                        worktree: Some(client::Worktree {
                            name: "feature-x".into(),
                            path: "/srv/app-wt".into(),
                            main: "/srv/app".into(),
                        }),
                        prefix: Some("src/lib".into()),
                        staged: 1,
                        unstaged: 2,
                        conflicted: 1,
                        untracked: Some(3),
                        // One file both staged and changed again.
                        changed: 6,
                        lines: Some(client::GitLines { added: 12, removed: 3 }),
                        ..git_repo(branch("fix"), "/srv/app-wt")
                    }),
                ),
                git_status(2, "/srv/app-wt"),
                git(
                    Some(2),
                    "/srv/app-wt",
                    repo_state(client::GitRepo {
                        upstream: Some(client::Upstream { name: "origin/gone".into(), ahead: 0, behind: 0, gone: true }),
                        worktree: Some(client::Worktree {
                            name: "feature-x".into(),
                            path: "/srv/app-wt".into(),
                            main: "/srv/app".into(),
                        }),
                        ..git_repo(client::Head::Detached { oid: "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678".into() }, "/srv/app-wt")
                    }),
                ),
            ],
        },
        Transcript {
            name: "client-git-repo-partial",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a status too slow with untracked files, read again without them, and past the output read (no untracked, no lines, partial); then an unborn branch with no commit.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status(1, "/srv/big"),
                git(
                    Some(1),
                    "/srv/big",
                    repo_state(client::GitRepo {
                        staged: 4,
                        unstaged: 9000,
                        untracked: None,
                        changed: 9002,
                        partial: true,
                        ..git_repo(branch("main"), "/srv/big")
                    }),
                ),
                git_status(2, "/srv/new"),
                git(
                    Some(2),
                    "/srv/new",
                    repo_state(client::GitRepo {
                        oid: None,
                        untracked: Some(1),
                        changed: 1,
                        ..git_repo(client::Head::Unborn { name: "main".into() }, "/srv/new")
                    }),
                ),
            ],
        },
        Transcript {
            name: "client-git-pushed",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: after a client's GIT_STATUS, a read the agent's finished tool call brought is pushed to the watcher as GIT with no req.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status(1, "/srv/app"),
                git(Some(1), "/srv/app", repo_state(git_repo(branch("main"), "/srv/app"))),
                git(
                    None,
                    "/srv/app",
                    repo_state(client::GitRepo {
                        untracked: Some(1),
                        unstaged: 1,
                        changed: 2,
                        lines: Some(client::GitLines { added: 4, removed: 0 }),
                        ..git_repo(branch("main"), "/srv/app")
                    }),
                ),
            ],
        },
        Transcript {
            name: "client-welcome-home",
            protocol: Protocol::Client4,
            about: "Protocol 4 home directory: the core says in its WELCOME which directory it expands ~ with, and the client asks for git state by the full path.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_home("/home/u"),
                git_status(1, "/home/u/src/api"),
                git(Some(1), "/home/u/src/api", client::GitState::NotARepo),
            ],
        },
        Transcript {
            name: "client-git-not-a-repo",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a directory in no repository.",
            steps: vec![hello_4(TOKEN), welcome_4_git(), git_status(1, "/tmp"), git(Some(1), "/tmp", client::GitState::NotARepo)],
        },
        Transcript {
            name: "client-git-no-git",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a host where git can't be started.",
            steps: vec![hello_4(TOKEN), welcome_4_git(), git_status(1, "/srv/app"), git(Some(1), "/srv/app", client::GitState::NoGit)],
        },
        Transcript {
            name: "client-git-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: git refusing a repository owned by another user, with its message.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status(1, "/srv/app"),
                git(
                    Some(1),
                    "/srv/app",
                    client::GitState::Refused {
                        message: "fatal: detected dubious ownership in repository at '/srv/app'".into(),
                    },
                ),
            ],
        },
        Transcript {
            name: "client-git-status-command",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: GIT_STATUS naming the command its reads run, git with an option before its own arguments, answered; a program that can't be started answered no_git; an empty command refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_git(),
                git_status_running(1, "/srv/app", &["git", "-c", "core.fsmonitor=false"]),
                git(Some(1), "/srv/app", repo_state(git_repo(branch("main"), "/srv/app"))),
                git_status_running(2, "/srv/web", &["/opt/missing/git"]),
                git(Some(2), "/srv/web", client::GitState::NoGit),
                git_status_running(3, "/srv/app", &[]),
                error(Some(3), None, "a git command names its program first, and this one is empty"),
            ],
        },
        Transcript {
            name: "client-git-timed-out",
            protocol: Protocol::Client4,
            about: "Protocol 4 git state: a status too slow even without untracked files.",
            steps: vec![hello_4(TOKEN), welcome_4_git(), git_status(1, "/srv/huge"), git(Some(1), "/srv/huge", client::GitState::TimedOut)],
        },
    ]
}

/// Added by `agents-quota-status`, within protocol 4 (its design decision
/// 7, the user's decision to amend it in place).
fn quota_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-welcome-quota",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: a core that takes QUOTA_READ says so with quota in its WELCOME.",
            steps: vec![hello_4(TOKEN), welcome_4_quota()],
        },
        Transcript {
            name: "client-quota-read",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: QUOTA_READ on a host with no agent offering quota is answered with the limits the ledger keeps, here none.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_quota(),
                quota_read(1),
                s(client::ToClient::Quota(client::Quota { req: 1, limits: Vec::new() })),
            ],
        },
        Transcript {
            name: "client-quota",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: QUOTA_READ is answered with the ledger's limits once the agents asked have answered: a Claude and a Codex quota snapshot (source quota) beside a Claude fallback report of another profile.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_quota(),
                quota_read(2),
                s(client::ToClient::Quota(client::Quota {
                    req: 2,
                    limits: vec![
                        client::UsageLimits {
                            profile: Some("Codex".into()),
                            agent: "codex-acp".into(),
                            source: "quota".into(),
                            reported_at: 1_797_578_100,
                            value: codex_quota_value(),
                            failed: None,
                        },
                        client::UsageLimits {
                            profile: Some("Claude".into()),
                            agent: CLAUDE_AGENT.into(),
                            source: "quota".into(),
                            reported_at: 1_797_577_800,
                            value: claude_quota_value(),
                            failed: None,
                        },
                        client::UsageLimits {
                            profile: Some("Claude (old)".into()),
                            agent: CLAUDE_AGENT.into(),
                            source: "claude".into(),
                            reported_at: 1_797_000_000,
                            value: sorted(json!({
                                "rateLimitType": "five_hour",
                                "resetsAt": 1_797_010_000,
                                "status": "allowed",
                                "utilization": 0.42,
                            })),
                            failed: None,
                        },
                    ],
                })),
            ],
        },
    ]
}

/// Antigravity's agent name, as its `initialize` gives it (agy 1.5.27).
const AGY_AGENT: &str = "Antigravity ACP Server";

/// Antigravity's limits as the ledger keeps them (`QuotaSnapshot`'s JSON,
/// source `agy_cli`), read by `agy usage --json`: two groups of models,
/// each with its week and 5-hour buckets as used shares, a full bucket
/// with no reset.
fn agy_quota_value() -> serde_json::Value {
    sorted(json!({
        "source": "agy_cli",
        "observed_at": 1_797_578_400,
        "pools": [
            {
                "id": "Gemini Models",
                "label": "Gemini Models",
                "description": "Models within this group: Gemini 4 Neon, Gemini 4 Carbon",
                "state": "available",
                "meters": [
                    {"id": "gemini-weekly", "label": "Weekly Limit Remaining", "window": "P7D", "share": 732, "resets_at": 1_797_961_389},
                    {"id": "gemini-5h", "label": "Five Hour Limit Remaining", "window": "PT5H", "share": 300, "resets_at": 1_797_582_000},
                ],
            },
            {
                "id": "Claude and GPT models",
                "label": "Claude and GPT models",
                "state": "available",
                "meters": [
                    {"id": "3p-weekly", "label": "Weekly Limit Remaining", "window": "P7D", "share": 500, "resets_at": 1_797_610_022},
                    {"id": "3p-5h", "label": "Five Hour Limit Remaining", "window": "PT5H", "share": 0},
                ],
            },
        ],
    }))
}

/// Added by `agents-usage-antigravity`, within the released protocol 4
/// (its design decision 7, the user's decision to amend it in place).
fn agy_quota_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-quota-read-session",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: a zone's QUOTA_READ names its session, and the answer holds the limits agy usage read for that session's Antigravity profile.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_quota(),
                c(client::ToCore::QuotaRead(client::QuotaRead { req: 3, session: Some(1), readers: Vec::new() })),
                s(client::ToClient::Quota(client::Quota {
                    req: 3,
                    limits: vec![client::UsageLimits {
                        profile: Some("Antigravity".into()),
                        agent: AGY_AGENT.into(),
                        source: "quota".into(),
                        reported_at: 1_797_578_400,
                        value: agy_quota_value(),
                        failed: None,
                    }],
                })),
            ],
        },
        Transcript {
            name: "client-quota-read-readers",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: the Usage section's QUOTA_READ names each Antigravity profile with its program and environment, and the answer holds what agy usage read for it.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_quota(),
                c(client::ToCore::QuotaRead(client::QuotaRead {
                    req: 4,
                    session: None,
                    readers: vec![
                        client::QuotaReader {
                            profile: "Antigravity".into(),
                            program: "agy".into(),
                            env: BTreeMap::from([
                                ("HOME".into(), "/home/dev".into()),
                                ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                            ]),
                        },
                        client::QuotaReader {
                            profile: "Antigravity (work)".into(),
                            program: "/opt/agy/bin/agy".into(),
                            env: BTreeMap::new(),
                        },
                    ],
                })),
                s(client::ToClient::Quota(client::Quota {
                    req: 4,
                    limits: vec![client::UsageLimits {
                        profile: Some("Antigravity".into()),
                        agent: "agy".into(),
                        source: "quota".into(),
                        reported_at: 1_797_578_400,
                        value: agy_quota_value(),
                        failed: None,
                    }],
                })),
            ],
        },
        Transcript {
            name: "client-quota-failed",
            protocol: Protocol::Client4,
            about: "Protocol 4 quota: a failed read of a profile's limits is answered with why and when, beside its last kept limits, or alone when no read succeeded.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_quota(),
                c(client::ToCore::QuotaRead(client::QuotaRead {
                    req: 5,
                    session: None,
                    readers: vec![
                        client::QuotaReader { profile: "Antigravity".into(), program: "agy".into(), env: BTreeMap::new() },
                        client::QuotaReader { profile: "Antigravity (laptop)".into(), program: "agy".into(), env: BTreeMap::new() },
                    ],
                })),
                s(client::ToClient::Quota(client::Quota {
                    req: 5,
                    limits: vec![
                        client::UsageLimits {
                            profile: Some("Antigravity".into()),
                            agent: AGY_AGENT.into(),
                            source: "quota".into(),
                            reported_at: 1_797_578_400,
                            value: agy_quota_value(),
                            failed: Some(client::LimitsFailure {
                                at: 1_797_582_100,
                                reason: "retrieving quota summary: failed to retrieve user quota summary".into(),
                            }),
                        },
                        client::UsageLimits {
                            profile: Some("Antigravity (laptop)".into()),
                            agent: "agy".into(),
                            source: "quota".into(),
                            reported_at: 1_797_582_100,
                            value: serde_json::Value::Null,
                            failed: Some(client::LimitsFailure {
                                at: 1_797_582_100,
                                reason: "agy wasn't found on this host".into(),
                            }),
                        },
                    ],
                })),
            ],
        },
    ]
}

fn reply(req: u64, session: u32, entry: u64, reply: client::Reply) -> Step {
    c(client::ToCore::AgentReply(client::AgentReply { req, session, entry, reply }))
}

/// A question of every field kind, asked for tool call `call_1`.
fn question_entry() -> serde_json::Value {
    json!({"type": "question", "call": "call_1", "message": "How should the project be set up?",
        "form": {"title": "Project setup", "fields": [
            {"key": "email", "title": "Email", "kind": "text", "format": "email", "required": true},
            {"key": "ratio", "kind": "number", "minimum": 0, "maximum": 1},
            {"key": "workers", "kind": "integer", "minimum": 1, "maximum": 10},
            {"key": "tests", "kind": "boolean", "title": "Write tests"},
            {"key": "question_0", "kind": "single", "title": "Database", "required": true,
                "choices": [{"value": "PostgreSQL", "title": "PostgreSQL", "preview": "```sql\nselect 1;\n```"},
                    {"value": "SQLite", "title": "SQLite"}],
                "other": {"key": "question_0_custom", "title": "Other"}},
            {"key": "question_1", "kind": "multi", "title": "Features", "max_items": 2,
                "choices": [{"value": "auth", "title": "Auth"}, {"value": "billing", "title": "Billing"}]}]}})
}

/// Added by `agents-form-elicitation`, within protocol 4 before it
/// shipped (its design decision 7).
fn reply_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-reply",
            protocol: Protocol::Client4,
            about: "Protocol 4 with questions: the agent asks a question of every field kind for a tool call and the turn blocks; an AGENT_REPLY submitting a value of every kind is refused for a missing required field, then answered OK and the question replied; a second question is skipped, and a reply to an answered question is refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/question.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Claude".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "Set up the project"),
                ok(2),
                transcript(
                    1,
                    vec![
                        added(1, text_entry("user", "Set up the project")),
                        turn(json!({"turn": "working"})),
                        added(
                            2,
                            json!({"type": "tool", "call": "call_1", "title": "AskUserQuestion", "kind": "other", "status": "pending"}),
                        ),
                        added(3, question_entry()),
                        turn(json!({"turn": "blocked"})),
                    ],
                ),
                reply(
                    3,
                    1,
                    3,
                    client::Reply::Submit {
                        values: BTreeMap::from([("ratio".into(), json!(0.5))]),
                    },
                ),
                error(Some(3), Some(1), "session 1: question 3: field `email` is required"),
                reply(
                    4,
                    1,
                    3,
                    client::Reply::Submit {
                        values: BTreeMap::from([
                            ("email".into(), json!("ada@example.com")),
                            ("ratio".into(), json!(0.5)),
                            ("workers".into(), json!(4)),
                            ("tests".into(), json!(true)),
                            ("question_0_custom".into(), json!("Redis")),
                            ("question_1".into(), json!(["billing", "auth"])),
                        ]),
                    },
                ),
                ok(4),
                transcript(
                    1,
                    vec![
                        json!({"event": "replied", "id": 3, "outcome": {"outcome": "answered", "values": {
                            "email": {"kind": "text", "value": "ada@example.com"},
                            "ratio": {"kind": "number", "value": 0.5},
                            "workers": {"kind": "integer", "value": 4},
                            "tests": {"kind": "boolean", "value": true},
                            "question_0_custom": {"kind": "text", "value": "Redis"},
                            "question_1": {"kind": "many", "value": ["billing", "auth"]}}}}),
                        turn(json!({"turn": "working"})),
                        added(4, json!({"type": "question", "message": "Anything else?",
                            "form": {"fields": [{"key": "notes", "kind": "text"}]}})),
                        turn(json!({"turn": "blocked"})),
                    ],
                ),
                reply(5, 1, 4, client::Reply::Skip),
                ok(5),
                transcript(
                    1,
                    vec![
                        json!({"event": "replied", "id": 4, "outcome": {"outcome": "skipped"}}),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                reply(6, 1, 4, client::Reply::Skip),
                error(Some(6), Some(1), "session 1: question 4 was already answered"),
            ],
        },
        Transcript {
            name: "client-agent-reply-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_REPLY is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                reply(2, 2, 1, client::Reply::Skip),
                error(Some(2), Some(2), "AGENT_REPLY needs client protocol 4"),
            ],
        },
    ]
}

fn clear(req: u64, session: u32) -> Step {
    c(client::ToCore::AgentClear(client::AgentClear {
        req,
        session,
        command: "fake-acp-agent".into(),
        args: vec!["--script".into(), "/home/u/clear.script".into()],
        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
        terminals: false,
        suggestions: client::Suggestions::On,
    }))
}

/// Added by `agents-clear-rename`, within protocol 4 before it shipped
/// (its design decision 2).
fn clear_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-clear",
            protocol: Protocol::Client4,
            about: "Protocol 4 clears: a core that takes them says so in its WELCOME; after one exchange AGENT_CLEAR is answered OK, a second while the first is under way is refused, and the cut (a cleared event through the last entry), the new conversation and the agent ready follow.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 4,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: true,
                    find_dirs: true,
                    clear: true,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/clear.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "hello"),
                ok(2),
                transcript(
                    1,
                    vec![
                        added(1, text_entry("user", "hello")),
                        turn(json!({"turn": "working"})),
                        added(2, text_entry("agent", "Hi.")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    ],
                ),
                clear(3, 1),
                ok(3),
                clear(4, 1),
                error(Some(4), Some(1), "session 1: a clear is under way"),
                transcript(
                    1,
                    vec![
                        json!({"event": "cleared", "through": 2}),
                        json!({"event": "conversation", "conversation": {"id": "sess-77a0", "cwd": "/home/u/src", "continuation": "resume_and_load"}}),
                        ready(),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-clear-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_CLEAR is refused, and a protocol 3 WELCOME takes no clears.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                clear(2, 2),
                error(Some(2), Some(2), "AGENT_CLEAR needs client protocol 4"),
            ],
        },
    ]
}

/// [`welcome_4_git`] from a core that takes `AGENT_SEND_NOW`.
fn welcome_4_send_now() -> Step {
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_git() else { unreachable!("a WELCOME") };
    s(client::ToClient::Welcome(client::Welcome { send_now: true, ..welcome }))
}

/// [`welcome_4_send_now`] from a core that takes paced transfers.
fn welcome_4_paced() -> Step {
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_send_now() else { unreachable!("a WELCOME") };
    s(client::ToClient::Welcome(client::Welcome { paced: true, ..welcome }))
}

/// Added by `agents-remote-control`, amending the released protocol 4 in
/// place (its design decision 5).
fn remote_control_transcripts() -> Vec<Transcript> {
    let remote = |req, session, on| c(client::ToCore::AgentRemote(client::AgentRemote { req, session, on }));
    let state = |state: serde_json::Value| json!({"event": "remote_control", "state": state});
    let connected = || state(json!({"remote": "on", "link": "https://claude.ai/code/session_1"}));
    let commands = |commands: serde_json::Value| json!({"event": "commands", "commands": commands});
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_paced() else { unreachable!("a WELCOME") };
    let Step::CoreToClient(client::ToClient::Welcome(old)) = welcome_4_paced() else { unreachable!("a WELCOME") };
    vec![
        Transcript {
            name: "client-agent-remote-control",
            protocol: Protocol::Client4,
            about: "Protocol 4 with Remote Control: a core that takes AGENT_REMOTE says so in its WELCOME. The agent offers the command and reports that it connected as it started; the client turns it off, then on, each changing until the agent answers. One it answers without saying brings the earlier state back with its words as a warning. While the agent works it is refused; once nothing is known the event has no state.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, remote: true, ..welcome })),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                transcript(1, vec![commands(json!([{"name": "remote-control",
                    "description": "Continue this session from claude.ai/code or the Claude mobile app; `off` disconnects",
                    "hint": "[session name | off]"}]))]),
                transcript(1, vec![connected()]),
                remote(2, 1, false),
                transcript(1, vec![state(json!({"remote": "changing", "on": false}))]),
                ok(2),
                transcript(1, vec![state(json!({"remote": "off"}))]),
                remote(3, 1, true),
                transcript(1, vec![state(json!({"remote": "changing", "on": true}))]),
                ok(3),
                transcript(1, vec![state(json!({"remote": "on"}))]),
                remote(4, 1, false),
                transcript(1, vec![state(json!({"remote": "changing", "on": false}))]),
                ok(4),
                transcript(
                    1,
                    vec![
                        state(json!({"remote": "on"})),
                        added(1, json!({"type": "notice", "level": "warning", "text": "Could not stop Remote Control: timed out"})),
                    ],
                ),
                prompt(5, 1, "hello"),
                ok(5),
                transcript(1, vec![added(2, text_entry("user", "hello")), turn(json!({"turn": "working"}))]),
                remote(6, 1, false),
                error(Some(6), Some(1), "session 1: the agent is working"),
                transcript(1, vec![json!({"event": "remote_control"})]),
            ],
        },
        Transcript {
            name: "client-agent-remote-control-old-core",
            protocol: Protocol::Client4,
            about: "A protocol 4 core from before Remote Control: its WELCOME doesn't take AGENT_REMOTE, so the client offers no change.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, ..old })),
            ],
        },
        Transcript {
            name: "client-agent-remote-control-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_REMOTE is refused, and a protocol 3 WELCOME doesn't take it.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.7.0".into(),
                    core_build: "c7d2".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                remote(2, 2, true),
                error(Some(2), Some(2), "AGENT_REMOTE needs client protocol 4"),
            ],
        },
    ]
}

/// Added by `agents-permission-rules`, amending the released protocol 4 in
/// place (its design decision 8).
fn rules_transcripts() -> Vec<Transcript> {
    let rule = |number, name: Option<&str>, decision, when: &str| client::RuleForm {
        decision,
        name: name.map(str::to_owned),
        number,
        when: when.into(),
    };
    let allow = || rule(1, Some("cargo test"), client::RuleDecision::Allow, "runs(\"cargo test\")");
    let deny = || rule(1, None, client::RuleDecision::Deny, "mentions(\"rm\")");
    let fetch = || rule(2, None, client::RuleDecision::Ask, ".kind == \"fetch\"");
    let rules = |global, profile| client::RulesForm {
        host: "local".into(),
        global,
        profile,
        own: vec!["/home/u/.config/brindle".into(), "/home/u/.local/state/brindle".into()],
    };
    let whole_list = |rules| client::RuleListForm::Ready { rules };
    let broken = |rules| client::RuleListForm::Broken { why: "rule 3: `def` isn't something a rule can use (at 1)".into(), rules };
    let whole = || rules(whole_list(vec![deny(), fetch()]), whole_list(vec![allow()]));
    let give = |req, session, rules| {
        c(client::ToCore::AgentRules(client::AgentRules { req, session, profile: "Agent".into(), rules }))
    };
    let pause = |req, session, paused| c(client::ToCore::AgentRulesPause(client::AgentRulesPause { req, session, paused }));
    let state = |state: serde_json::Value| json!({"event": "rules", "state": state});
    let spawn = |rules| {
        c(client::ToCore::SpawnAgent(client::SpawnAgent {
            req: 1,
            command: "fake-acp-agent".into(),
            cwd: Some("~/src".into()),
            env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
            policy: Policy::Detach,
            profile: Some("Agent".into()),
            rules,
            ..Default::default()
        }))
    };
    let ruled = || {
        let mut entry = permission_entry(Some("call_1"), "cargo test -p app");
        entry["outcome"] = json!({"outcome": "ruled", "option": "allow-once",
            "rule": {"list": "profile", "number": 1, "name": "cargo test", "decision": "allow"}});
        entry
    };
    let waiting = || {
        let mut entry = permission_entry(Some("call_2"), "cat ~/.config/brindle/config.toml");
        entry["asks"] = json!({"by_hand": {"why": "own_files"}});
        entry
    };
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_paced() else { unreachable!("a WELCOME") };
    let Step::CoreToClient(client::ToClient::Welcome(old)) = welcome_4_paced() else { unreachable!("a WELCOME") };
    let kept = |rules| {
        ch(holder::ToHolder::SetMeta(holder::SetMeta {
            session: 1,
            meta: holder::SessionMeta {
                key: KEY.into(),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                rules: Some(rules),
                started: 1_794_000_000,
                ..Default::default()
            }
            .to_value(),
        }))
    };
    let none = || client::Welcome { protocol: 3, core_version: "0.7.0".into(), ..old.clone() };
    let tries = old.clone();
    let ask = |req, session, entry, thread, when: Option<&str>| {
        c(client::ToCore::AgentRuleTry(client::AgentRuleTry { req, session, entry, thread, when: when.map(str::to_owned) }))
    };
    let tried = |req, tried| s(client::ToClient::AgentRuleTried(client::AgentRuleTried { req, session: 1, tried }));
    let waits = |suggestions, would_allow| client::RuleTried::Waits { suggestions, would_allow, command: None };
    let offer = |allows, filter: &str| client::RuleSuggestion { allows, filter: filter.into() };
    vec![
        Transcript {
            name: "client-agent-rules",
            protocol: Protocol::Client4,
            about: "Protocol 4 with permission rules: a core that takes them says so in its WELCOME, and the agent starts with both of the user's lists. A rule decides a request as it comes, and the log says which; another is a person's, and says why no rule may allow it. The client replaces the rules, one list now with an error, then pauses and resumes them, and replaces those of the profile's detached sessions. It is refused for a session that another client has. A fork of a paused session starts paused.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, remote: true, rules: true, ..welcome })),
                spawn(Some(Box::new(whole()))),
                spawned(1, 1, 5000),
                transcript(1, vec![state(json!({"allow": 1, "ask": 1, "deny": 1}))]),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "test it"),
                ok(2),
                transcript(1, vec![added(1, text_entry("user", "test it")), turn(json!({"turn": "working"}))]),
                transcript(1, vec![added(2, ruled())]),
                transcript(1, vec![added(3, waiting()), turn(json!({"turn": "blocked"}))]),
                give(3, Some(1), rules(broken(vec![deny()]), whole_list(vec![allow()]))),
                transcript(
                    1,
                    vec![
                        added(4, notice("Permission rules changed. Now 1 allow, 0 ask, 1 deny. The global list has an error, so nothing is allowed.")),
                        state(json!({"allow": 1, "ask": 0, "deny": 1, "broken": ["global"]})),
                    ],
                ),
                ok(3),
                pause(4, 1, true),
                transcript(1, vec![state(json!({"allow": 1, "ask": 0, "deny": 1, "paused": true, "broken": ["global"]}))]),
                ok(4),
                pause(5, 1, false),
                transcript(1, vec![state(json!({"allow": 1, "ask": 0, "deny": 1, "broken": ["global"]}))]),
                ok(5),
                give(6, None, whole()),
                ok(6),
                give(7, Some(2), whole()),
                error(Some(7), Some(2), "session 2 isn't attached to this client"),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 8,
                    command: "fake-acp-agent".into(),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    conversation: Some(client::AgentConversation { id: "f1".into(), cwd: "/home/u/src".into(), kept: Vec::new() }),
                    rules: Some(Box::new(whole())),
                    rules_paused: true,
                    ..Default::default()
                })),
                spawned(8, 3, 5000),
                transcript(3, vec![state(json!({"allow": 1, "ask": 1, "deny": 1, "paused": true}))]),
            ],
        },
        Transcript {
            name: "client-agent-rules-old-core",
            protocol: Protocol::Client4,
            about: "A protocol 4 core from before permission rules: its WELCOME doesn't take them, so the client starts the agent without them and sends none.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, remote: true, ..old.clone() })),
                spawn(None),
                spawned(1, 1, 5000),
            ],
        },
        Transcript {
            name: "client-agent-rules-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_RULES or AGENT_RULES_PAUSE is refused, and a protocol 3 WELCOME doesn't take them.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    ..none()
                })),
                give(2, Some(2), whole()),
                error(Some(2), Some(2), "AGENT_RULES needs client protocol 4"),
                pause(3, 2, true),
                error(Some(3), Some(2), "AGENT_RULES_PAUSE needs client protocol 4"),
            ],
        },
        Transcript {
            name: "client-agent-rule-try",
            protocol: Protocol::Client4,
            about: "Protocol 4 with permission rules: the client asks what a rule could say to allow a request that waits, and tries filters on it. The core answers what each suggestion allows, whether the filter would allow the request, that this core can't use one, that the request waits no more, and that it can't read it again. A newer try takes the place of one that waits, a request of a subagent is named with its thread, and a suggestion of a kind that the client doesn't know is read as one. It is refused for a session that another client has.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, remote: true, rules: true, ..tries })),
                ask(2, 1, 3, None, None),
                tried(
                    2,
                    waits(
                        vec![
                            offer(client::RuleAllows::ThisCommand, ".command == \"cargo test\" and .directory == null and .cwd == \"/w\""),
                            offer(client::RuleAllows::ShortArguments { words: "cargo test".into() }, "runs(\"cargo test\") and (.command | contains(\"--\") or contains(\"/\") or contains(\".toml\") | not)"),
                        ],
                        None,
                    ),
                ),
                ask(3, 1, 3, None, Some("runs(\"cargo test\")")),
                tried(3, waits(vec![offer(client::RuleAllows::AnyArguments { words: "ls".into() }, "runs(\"ls\")")], Some(true))),
                ask(4, 1, 3, None, Some("runs(\"make\")")),
                ask(5, 1, 3, None, Some("range(1e12)")),
                error(Some(4), Some(1), "a newer AGENT_RULE_TRY took its place"),
                tried(5, client::RuleTried::Refused { why: "`range` isn't something a rule can use (at 1)".into() }),
                ask(6, 1, 1, Some(2), None),
                tried(
                    6,
                    waits(
                        vec![
                            offer(client::RuleAllows::ChangeFiles, ".kind == \"edit\" and (.paths | all(. == \"/w/a.rs\"))"),
                            offer(client::RuleAllows::ChangeDirectory, ".kind == \"edit\" and inside(.cwd)"),
                            offer(client::RuleAllows::ReadFiles, ".kind == \"read\" and (.paths | all(. == \"/w/a.rs\"))"),
                            offer(client::RuleAllows::ReadDirectory, ".kind == \"read\" and inside(.cwd)"),
                            offer(
                                client::RuleAllows::ThisTool { server: "github".into(), tool: "get_issue".into() },
                                ".mcp.server == \"github\" and .mcp.tool == \"get_issue\"",
                            ),
                            offer(client::RuleAllows::ThisUrl, ".kind == \"fetch\" and .rawInput.url == \"https://a.example/\""),
                            offer(client::RuleAllows::Unknown { kind: "this_host".into() }, ".kind == \"fetch\""),
                        ],
                        None,
                    ),
                ),
                ask(7, 1, 2, None, Some("true")),
                tried(7, client::RuleTried::Gone),
                ask(8, 1, 1, None, None),
                tried(8, client::RuleTried::Lost),
                ask(9, 2, 1, None, None),
                error(Some(9), Some(2), "session 2 isn't attached to this client"),
            ],
        },
        // OpenSpec change `agents-rules-joined-commands`: protocol 4, amended.
        Transcript {
            name: "client-agent-rule-try-parts",
            protocol: Protocol::Client4,
            about: "Protocol 4 with permission rules for joined commands: the core suggests one rule for the parts of a command, and for Codex's command on Windows it says the command that rules see, which isn't the one in the log.",
            steps: vec![
                hello_4(TOKEN),
                s(client::ToClient::Welcome(client::Welcome { small_pictures: true, remote: true, rules: true, ..old.clone() })),
                ask(2, 1, 3, None, None),
                tried(
                    2,
                    waits(
                        vec![
                            offer(client::RuleAllows::ThisCommand, ".command == \"cargo build && ls\" and .directory == null and .cwd == \"/w\""),
                            offer(
                                client::RuleAllows::Parts {
                                    each: vec![
                                        client::AllowedCommand { words: "cargo build".into(), short: true },
                                        client::AllowedCommand { words: "ls".into(), short: false },
                                    ],
                                },
                                "runs(\"cargo build\") and (.command | contains(\"--\") | not) or runs(\"ls\")",
                            ),
                        ],
                        None,
                    ),
                ),
                ask(3, 1, 4, None, Some("runs(\"Get-Content\")")),
                tried(
                    3,
                    client::RuleTried::Waits { suggestions: Vec::new(), would_allow: Some(true), command: Some("Get-Content notes.txt".into()) },
                ),
            ],
        },
        Transcript {
            name: "client-agent-rule-try-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_RULE_TRY is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    ..none()
                })),
                ask(2, 2, 1, None, None),
                error(Some(2), Some(2), "AGENT_RULE_TRY needs client protocol 4"),
            ],
        },
        Transcript {
            name: "holder-meta-rules",
            protocol: Protocol::Holder,
            about: "H1 version 3: the core keeps an agent session's permission rules and their pause in its meta, for the next core, and says when there were some that it couldn't keep.",
            steps: vec![
                ch(holder::ToHolder::Hello(holder::Hello { min: 1, max: 3, core_build: "b1d0".into(), instance: 1 })),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 3,
                    build: "b1d0".into(),
                    pid: 4243,
                    previous: Previous::None,
                    sessions: Vec::new(),
                })),
                kept(holder::KeptRules::Whole { paused: false, rules: whole() }),
                kept(holder::KeptRules::Whole { paused: true, rules: rules(broken(vec![deny()]), whole_list(Vec::new())) }),
                kept(holder::KeptRules::Lost { paused: false }),
                kept(holder::KeptRules::Lost { paused: true }),
            ],
        },
    ]
}

/// Added by `agents-small-thumbnails`, amending the released protocol 4 in
/// place (its design decision 8).
fn small_pictures_transcript() -> Transcript {
    let Step::CoreToClient(client::ToClient::Welcome(welcome)) = welcome_4_paced() else { unreachable!("a WELCOME") };
    let small = png_bytes(21);
    let store = "20261224-0123456789abcdef";
    let picture = |name: &str, id: u64, bytes: u64| {
        json!({"name": name, "path": format!("out/{name}"), "state": "there",
            "original": {"path": format!("/home/u/src/out/{name}"), "bytes": bytes, "modified": 1_766_448_000_000_000_000_i64},
            "copy": {"state": "kept", "store": store, "id": id, "picture": {"kind": "png", "width": 4000, "height": 3000}}})
    };
    let read = |req, id, offset| {
        c(client::ToCore::AgentReadAttachment(client::AgentReadAttachment {
            req,
            session: 1,
            store: client::KeptStore::Sent,
            id,
            offset,
            length: NonZeroU64::new(16),
            within: client::PictureEdge::new(264),
        }))
    };
    let refused = |req, message: &str, picture| {
        s(client::ToClient::Error(client::ErrorMessage { req: Some(req), session: Some(1), message: message.into(), picture: Some(picture) }))
    };
    Transcript {
        name: "client-agent-small-pictures",
        protocol: Protocol::Client4,
        about: "Protocol 4 with small pictures: a core that makes them says so in its WELCOME. A sent image is read within an edge, in two pieces whose offsets and total are the small PNG's; one that can't be drawn and one the core couldn't try are refused with the reason, and one whose copy is gone without.",
        steps: vec![
            hello_4(TOKEN),
            s(client::ToClient::Welcome(client::Welcome { small_pictures: true, ..welcome })),
            c(client::ToCore::SpawnAgent(client::SpawnAgent {
                req: 1,
                command: "fake-acp-agent".into(),
                cwd: Some("/home/u/src".into()),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                tools: true,
                ..Default::default()
            })),
            spawned(1, 1, 5000),
            transcript(1, vec![conversation("resume"), ready()]),
            transcript(
                1,
                vec![json!({"event": "added", "id": 1, "entry": {"type": "sent", "files": {"state": "looked", "files": [
                    picture("a.png", 1, 3_145_728), picture("b.png", 2, 70_000), picture("c.png", 3, 70_001), picture("d.png", 4, 70_002)]}}})],
            ),
            read(2, 1, 0),
            piece(2, 1, 1, 0, small.len(), &small[..16]),
            read(3, 1, 16),
            piece(3, 1, 1, 16, small.len(), &small[16..]),
            read(4, 2, 0),
            refused(4, "session 1: sent file 2 can't be drawn", client::NoPicture::Undrawable),
            read(5, 3, 0),
            refused(5, "session 1: no small picture of sent file 3 can be made", client::NoPicture::Unavailable),
            read(6, 4, 0),
            error(Some(6), Some(1), "session 1: sent file 4 is no longer kept"),
        ],
    }
}

/// Added by `remotes-pace-transfers`, amending the released protocol 4 in
/// place (its design decision 8).
fn paced_transcript() -> Transcript {
    const PIECE: usize = 16;
    let image = png_bytes(PIECE * 2 + 5);
    let begin = |req, bytes| {
        c(client::ToCore::AgentUploadBegin(client::AgentUploadBegin {
            req,
            session: 1,
            upload: req,
            kind: client::UploadKind::Png,
            name: "shot.png".into(),
            bytes,
            acks: true,
        }))
    };
    let got = |upload, got| s(client::ToClient::AgentUploadGot(client::AgentUploadGot { session: 1, upload, got }));
    let read = |req, offset, length| {
        let (store, length) = (client::KeptStore::Attachments, NonZeroU64::new(length));
        c(client::ToCore::AgentReadAttachment(client::AgentReadAttachment { req, session: 1, store, id: 1, offset, length, within: None }))
    };
    Transcript {
        name: "client-agent-paced",
        protocol: Protocol::Client4,
        about: "Protocol 4 with paced transfers: a core that takes them says so in its WELCOME. An upload that asks for acknowledgements gets one for each piece, in order, saying how much has arrived; one past its stated length is acknowledged too, and its end says why it failed. The kept image is then read back by reads with a length, two of them on their way at once, the last one longer than what is left.",
        steps: vec![
            hello_4(TOKEN),
            welcome_4_paced(),
            c(client::ToCore::SpawnAgent(client::SpawnAgent {
                req: 1,
                command: "fake-acp-agent".into(),
                cwd: Some("~/src".into()),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                ..Default::default()
            })),
            spawned(1, 1, 5000),
            transcript(1, vec![conversation("resume_and_load"), ready()]),
            begin(2, image.len() as u64),
            ok(2),
            chunk(1, 2, &image[..PIECE]),
            chunk(1, 2, &image[PIECE..PIECE * 2]),
            got(2, PIECE as u64),
            got(2, PIECE as u64 * 2),
            chunk(1, 2, &image[PIECE * 2..]),
            end(3, 1, 2),
            got(2, image.len() as u64),
            ok(3),
            begin(4, 8),
            ok(4),
            chunk(1, 4, &image[..PIECE]),
            got(4, PIECE as u64),
            chunk(1, 4, &image[PIECE..PIECE + 4]),
            got(4, PIECE as u64 + 4),
            end(5, 1, 4),
            error(Some(5), Some(1), "session 1: upload 4 got more than its 8 bytes"),
            prompt_with(6, 1, "what is wrong here?", vec![upload(2)]),
            ok(6),
            transcript(
                1,
                vec![
                    added(
                        1,
                        json!({"type": "user", "text": "what is wrong here?", "attachments": [
                            {"kind": "image", "id": 1, "name": "shot.png", "type": "png", "bytes": image.len()},
                        ]}),
                    ),
                    turn(json!({"turn": "working"})),
                ],
            ),
            read(7, 0, PIECE as u64),
            read(8, PIECE as u64, PIECE as u64),
            piece(7, 1, 1, 0, image.len(), &image[..PIECE]),
            piece(8, 1, 1, PIECE as u64, image.len(), &image[PIECE..PIECE * 2]),
            read(9, PIECE as u64 * 2, PIECE as u64),
            piece(9, 1, 1, PIECE as u64 * 2, image.len(), &image[PIECE * 2..]),
        ],
    }
}

fn send_now(req: u64, session: u32) -> Step {
    c(client::ToCore::AgentSendNow(client::AgentRequest { req, session }))
}

/// Added by `agents-prompt-ghost-text-send-now`, amending the released
/// protocol 4 in place (its design decision 7).
fn send_now_transcripts() -> Vec<Transcript> {
    let spawn = || {
        c(client::ToCore::SpawnAgent(client::SpawnAgent {
            req: 1,
            command: "fake-acp-agent".into(),
            cwd: Some("~/src".into()),
            env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
            policy: Policy::Detach,
            profile: Some("Agent".into()),
            ..Default::default()
        }))
    };
    let steering = json!({"event": "agent", "state": {"agent": "ready", "name": "fake-acp-agent", "version": "1.0.0", "steering": true}});
    let working = |entry: u64| vec![added(entry, text_entry("user", "hello")), turn(json!({"turn": "working"}))];
    vec![
        Transcript {
            name: "client-agent-send-now-steered",
            protocol: Protocol::Client4,
            about: "Protocol 4 sending now: a core that takes AGENT_SEND_NOW says so in its WELCOME. With an agent whose ready state takes steering, the waiting prompt is given to the running turn: the slot says sending, then empties as the prompt becomes a user entry, the turn going on. With nothing waiting it is refused. A second prompt whose answer couldn't be read is held as unconfirmed.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_send_now(),
                spawn(),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), steering]),
                prompt(2, 1, "hello"),
                ok(2),
                transcript(1, working(1)),
                prompt(3, 1, "and the changelog"),
                ok(3),
                transcript(1, vec![queue(json!({"slot": "waiting", "text": "and the changelog"}))]),
                send_now(4, 1),
                transcript(1, vec![queue(json!({"slot": "sending", "text": "and the changelog", "how": "steering"}))]),
                ok(4),
                transcript(1, vec![queue(json!({"slot": "empty"})), added(2, text_entry("user", "and the changelog"))]),
                send_now(5, 1),
                error(Some(5), Some(1), "session 1: nothing is queued"),
                prompt(6, 1, "and the docs"),
                ok(6),
                transcript(1, vec![queue(json!({"slot": "waiting", "text": "and the docs"}))]),
                send_now(7, 1),
                transcript(1, vec![queue(json!({"slot": "sending", "text": "and the docs", "how": "steering"}))]),
                ok(7),
                transcript(
                    1,
                    vec![queue(json!({"slot": "held", "text": "and the docs", "reason": {"hold": "unconfirmed"}}))],
                ),
            ],
        },
        Transcript {
            name: "client-agent-send-now-stopped",
            protocol: Protocol::Client4,
            about: "Protocol 4 sending now with an agent that takes no steering: the turn is stopped, the slot saying so, and the prompt sent at its end.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_send_now(),
                spawn(),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "hello"),
                ok(2),
                transcript(1, working(1)),
                prompt(3, 1, "stop that"),
                ok(3),
                transcript(1, vec![queue(json!({"slot": "waiting", "text": "stop that"}))]),
                send_now(4, 1),
                transcript(
                    1,
                    vec![
                        queue(json!({"slot": "sending", "text": "stop that", "how": "stopping"})),
                        turn(json!({"turn": "cancelling"})),
                    ],
                ),
                ok(4),
                transcript(
                    1,
                    vec![
                        turn(json!({"turn": "ended", "stop": {"reason": "cancelled"}})),
                        queue(json!({"slot": "empty"})),
                        added(2, text_entry("user", "stop that")),
                        turn(json!({"turn": "working"})),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-send-now-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_SEND_NOW is refused, and a protocol 3 WELCOME doesn't take it.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.7.0".into(),
                    core_build: "c7d2".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                send_now(2, 2),
                error(Some(2), Some(2), "AGENT_SEND_NOW needs client protocol 4"),
            ],
        },
    ]
}

fn welcome_4_manage() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: true,
        usage: true,
        manage: true,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn rewind(req: u64, session: u32, entry: u64) -> Step {
    c(client::ToCore::AgentRewind(client::AgentRewind { req, session, entry }))
}

fn fork(req: u64, session: u32, entry: Option<u64>) -> Step {
    c(client::ToCore::AgentFork(client::AgentFork { req, session, entry }))
}

fn forked(req: u64, session: u32, id: &str) -> Step {
    s(client::ToClient::AgentForked(client::AgentForked {
        req,
        session,
        conversation: client::AgentConversation { id: id.into(), cwd: "/home/u/src".into(), kept: Vec::new() },
    }))
}

fn archive(req: u64, session: u32, conversation: &str, archived: bool) -> Step {
    c(client::ToCore::AgentArchive(client::AgentArchive {
        req,
        session,
        conversation: conversation.into(),
        archived,
    }))
}

fn rename(req: u64, session: u32, conversation: &str, title: &str) -> Step {
    c(client::ToCore::AgentRename(client::AgentRename {
        req,
        session,
        conversation: conversation.into(),
        title: title.into(),
    }))
}

fn indexed(
    id: &str,
    title: &str,
    archived: bool,
    state: Option<client::RowState>,
    prompted: Option<&str>,
) -> client::ListedConversation {
    client::ListedConversation {
        id: id.into(),
        title: Some(title.into()),
        updated: Some("2026-12-11T23:58:40Z".into()),
        archived,
        state,
        prompted: prompted.map(str::to_owned),
    }
}

/// The last page of a list from an agent that serves its index.
fn index_page(req: u64, session: u32, conversations: Vec<client::ListedConversation>) -> Step {
    s(client::ToClient::AgentConversations(client::AgentConversations {
        req,
        session,
        conversations,
        next: None,
        index: true,
    }))
}

/// A user entry with a point (`agents-air-session-management`, decision 3).
fn pointed_user(text: &str, cursor: &str, uses: &str) -> serde_json::Value {
    json!({"type": "user", "text": text, "point": {"cursor": cursor, "uses": uses}})
}

fn welcome_4_background() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: true,
        usage: true,
        manage: true,
        background: true,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn watch(req: u64, session: u32, thread: Option<u32>) -> Step {
    c(client::ToCore::AgentWatch(client::AgentWatch { req, session, thread }))
}

fn stop_task(req: u64, session: u32, task: &str) -> Step {
    c(client::ToCore::AgentStopTask(client::AgentStopTask { req, session, task: task.into() }))
}

fn goal(req: u64, session: u32, action: client::GoalAction) -> Step {
    c(client::ToCore::AgentGoal(client::AgentGoal { req, session, action }))
}

/// A `TRANSCRIPT` of subagent thread `thread`'s `events`.
fn thread_transcript(session: u32, thread: u32, events: Vec<serde_json::Value>) -> Step {
    s(client::ToClient::Transcript(client::Transcript {
        session,
        thread: Some(thread),
        events: events.into_iter().map(sorted).collect(),
    }))
}

/// One `AGENT_PAGE` frame of subagent thread `thread`'s `events`, the last
/// when `last` is given.
fn thread_page(req: u64, session: u32, thread: u32, events: Vec<serde_json::Value>, last: Option<bool>) -> Step {
    s(client::ToClient::AgentPage(client::AgentPage {
        req,
        session,
        thread: Some(thread),
        events: events.into_iter().map(sorted).collect(),
        last: last.map(|more| client::PageEnd { more }),
    }))
}

/// Subagent thread 1's record (`agents-air-background-work`, decision 4).
fn child(state: serde_json::Value) -> serde_json::Value {
    json!({"event": "child", "child": {"thread": 1, "name": "Explore", "task": "List the files here",
        "call": 2, "state": state}})
}

/// Subagent thread 1's request `entry`, told to the main conversation
/// (`agents-breadcrumb-menus`, decision 4), about `call` when its log holds
/// it.
fn asked(entry: u64, request: serde_json::Value, call: Option<serde_json::Value>) -> serde_json::Value {
    let mut event = json!({"event": "asked", "thread": 1, "entry": entry, "request": request});
    if let Some(call) = call {
        event["call"] = call;
    }
    event
}

/// That request settled.
fn ask_settled(entry: u64) -> serde_json::Value {
    json!({"event": "ask_settled", "thread": 1, "entry": entry})
}

fn answer_subagent(req: u64, entry: u64, option: &str) -> Step {
    c(client::ToCore::AgentPermission(client::AgentPermission {
        req,
        session: 1,
        entry,
        option: Some(option.into()),
        thread: Some(1),
    }))
}

/// Background task `b1`, a command (decision 7).
fn task(state: &str) -> serde_json::Value {
    json!({"event": "task", "task": {"id": "b1", "name": "ping", "kind": {"kind": "shell"},
        "description": "ping localhost", "call": 3, "state": state, "stoppable": true}})
}

/// The agent's goal (decision 12), or none.
fn goal_event(status: Option<&str>) -> serde_json::Value {
    match status {
        Some(status) => json!({"event": "goal", "goal": {"objective": "Make notes.txt list three fruits",
            "status": status, "tokens": 6149, "seconds": 17, "actions": ["pause", "resume", "clear"]}}),
        None => json!({"event": "goal"}),
    }
}

/// Added by `agents-air-background-work`, within protocol 4 before it
/// shipped (its design decision 14).
fn background_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-background",
            protocol: Protocol::Client4,
            about: "Protocol 4 with background work: a core that takes it says so in its WELCOME; a turn's subagent and background command reach the main transcript as child and task events beside its tool calls; AGENT_WATCH of the subagent's thread is answered by its page and then its live TRANSCRIPTs, which carry the thread; a permission request in it is answered with the thread, and fetched with it; a watch of main is answered OK, and one of an unknown thread refused; AGENT_STOP_TASK is answered OK after the task's stopped state, and refused once it has ended; AGENT_GOAL pauses, resumes and clears the goal.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_background(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/background.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Claude".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "Explore and ping"),
                ok(2),
                transcript(
                    1,
                    vec![
                        added(1, text_entry("user", "Explore and ping")),
                        turn(json!({"turn": "working"})),
                        added(2, json!({"type": "tool", "call": "toolu_2", "title": "Explore", "kind": "other",
                            "status": "in_progress", "hint": {"kind": "subagent"}})),
                        child(json!({"state": "running"})),
                        added(3, json!({"type": "tool", "call": "toolu_3", "title": "ping localhost", "kind": "execute",
                            "status": "completed", "backgrounded": true})),
                        task("running"),
                    ],
                ),
                watch(3, 1, Some(1)),
                thread_page(
                    3,
                    1,
                    1,
                    vec![added(1, text_entry("relayed", "List the files here")), turn(json!({"turn": "working"}))],
                    Some(false),
                ),
                thread_transcript(1, 1, vec![added(2, permission_entry(Some("toolu_9"), "Read the directory"))]),
                transcript(
                    1,
                    vec![
                        child(json!({"state": "blocked"})),
                        asked(2, permission_entry(Some("toolu_9"), "Read the directory"), None),
                    ],
                ),
                answer_subagent(4, 2, "allow-once"),
                ok(4),
                thread_transcript(1, 1, vec![json!({"event": "answered", "id": 2, "outcome": {"outcome": "selected", "option": "allow-once"}})]),
                transcript(1, vec![child(json!({"state": "running"})), ask_settled(2)]),
                c(client::ToCore::AgentFetch(client::AgentFetch {
                    req: 5,
                    session: 1,
                    before: 1,
                    max_bytes: 262_144,
                    thread: Some(1),
                })),
                thread_page(5, 1, 1, Vec::new(), Some(false)),
                watch(6, 1, None),
                ok(6),
                watch(7, 1, Some(7)),
                error(Some(7), Some(1), "session 1: no subagent thread 7"),
                stop_task(8, 1, "b1"),
                transcript(1, vec![task("stopped")]),
                ok(8),
                stop_task(9, 1, "b1"),
                error(Some(9), Some(1), "session 1: b1 had already ended"),
                transcript(1, vec![goal_event(Some("active"))]),
                goal(10, 1, client::GoalAction::Pause),
                transcript(1, vec![goal_event(Some("paused"))]),
                ok(10),
                goal(11, 1, client::GoalAction::Resume),
                transcript(1, vec![goal_event(Some("active"))]),
                ok(11),
                goal(12, 1, client::GoalAction::Clear),
                transcript(1, vec![goal_event(None)]),
                ok(12),
            ],
        },
        // Added by `agents-breadcrumb-menus`, amending protocol 4 in place
        // by the user's decision (its design decisions 4 and 5).
        Transcript {
            name: "client-agent-subagent-asks",
            protocol: Protocol::Client4,
            about: "Protocol 4 tells a client that watches no subagent of a subagent's permission request: asked with its tool call beside the main transcript's events, again when the call changes; the first answer, naming the thread, settles it and a second is refused; another request is settled by the subagent's end with no answer from the client; a client that attaches while one waits gets it in its replay. A watched subagent's newest entry is cut when it alone is too large for its log.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_background(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/asks.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Claude".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(
                    1,
                    vec![
                        conversation("resume_and_load"),
                        ready(),
                        child(json!({"state": "running"})),
                    ],
                ),
                transcript(
                    1,
                    vec![
                        child(json!({"state": "blocked"})),
                        asked(2, permission_entry(Some("toolu_9"), "npm test"), Some(json!({"type": "tool",
                            "call": "toolu_9", "title": "npm test", "kind": "execute", "status": "pending"}))),
                    ],
                ),
                transcript(
                    1,
                    vec![asked(2, permission_entry(Some("toolu_9"), "npm test"), Some(json!({"type": "tool",
                        "call": "toolu_9", "title": "npm test", "kind": "execute", "status": "pending",
                        "input": "{\"command\":\"npm test\"}"})))],
                ),
                answer_subagent(2, 2, "allow-once"),
                ok(2),
                transcript(1, vec![child(json!({"state": "running"})), ask_settled(2)]),
                answer_subagent(3, 2, "reject-once"),
                error(Some(3), Some(1), "session 1: permission request 2 was already answered"),
                transcript(
                    1,
                    vec![
                        child(json!({"state": "blocked"})),
                        asked(3, permission_entry(None, "Read the directory"), None),
                    ],
                ),
                transcript(
                    1,
                    vec![child(json!({"state": "ended", "end": {"end": "completed"}})), ask_settled(3)],
                ),
                watch(4, 1, Some(1)),
                thread_page(
                    4,
                    1,
                    1,
                    vec![added(1, text_entry("agent", "A long message, to its end")), turn(json!({"turn": "working"}))],
                    Some(false),
                ),
                thread_transcript(1, 1, vec![json!({"event": "cut", "id": 1, "entry": text_entry("agent", "to its end")})]),
            ],
        },
        Transcript {
            name: "client-agent-background-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_WATCH, AGENT_STOP_TASK or AGENT_GOAL is refused, and a protocol 3 WELCOME takes none of them.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                watch(2, 2, Some(1)),
                error(Some(2), Some(2), "AGENT_WATCH needs client protocol 4"),
                stop_task(3, 2, "b1"),
                error(Some(3), Some(2), "AGENT_STOP_TASK needs client protocol 4"),
                goal(4, 2, client::GoalAction::Pause),
                error(Some(4), Some(2), "AGENT_GOAL needs client protocol 4"),
            ],
        },
    ]
}

/// Added by `agents-air-session-management`, within protocol 4 before it
/// shipped (its design decision 13).
fn manage_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-rewind-fork",
            protocol: Protocol::Client4,
            about: "Protocol 4 rewinds and forks: a core that takes them says so in its WELCOME; a conversation whose agent forks gets a point on its second prompt; AGENT_REWIND to it is answered OK after the rewound event and its notice, and a second to a message without a point is refused; AGENT_FORK before a message and of the whole conversation are each answered with AGENT_FORKED naming the new conversation.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_manage(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/cursors.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Claude".into()),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(
                    1,
                    vec![
                        json!({"event": "conversation", "conversation": {"id": CONVERSATION, "cwd": "/home/u/src", "continuation": "resume_and_load", "fork": true}}),
                        ready(),
                    ],
                ),
                prompt(2, 1, "Say one"),
                ok(2),
                transcript(
                    1,
                    vec![
                        added(1, text_entry("user", "Say one")),
                        turn(json!({"turn": "working"})),
                        added(2, text_entry("agent", "One")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    ],
                ),
                prompt(3, 1, "Say two"),
                ok(3),
                transcript(
                    1,
                    vec![
                        added(3, text_entry("user", "Say two")),
                        json!({"event": "pointed", "id": 3, "point": {"cursor": "before:9a4c5158", "uses": "fork_and_rewind"}}),
                        turn(json!({"turn": "working"})),
                        added(4, text_entry("agent", "Two")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    ],
                ),
                fork(4, 1, Some(3)),
                forked(4, 1, "sess-41"),
                fork(5, 1, None),
                forked(5, 1, "sess-42"),
                rewind(6, 1, 3),
                transcript(
                    1,
                    vec![
                        json!({"event": "rewound", "from": 3}),
                        added(3, notice("Rewound the conversation. Files the removed turns changed weren't changed back.")),
                    ],
                ),
                ok(6),
                rewind(7, 1, 1),
                error(Some(7), Some(1), "session 1: this message can't be rewound to"),
            ],
        },
        Transcript {
            name: "client-agent-replay-points",
            protocol: Protocol::Client4,
            about: "A protocol 4 replay of a conversation with points carries each in its user entry's added event, and a point cleared live is a pointed event without one.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_manage(),
                c(client::ToCore::Attach(client::Attach { req: 1, session: 1, cols: 0, rows: 0, page: None })),
                s(client::ToClient::ReplayStart(client::ReplayStart { req: Some(1), session: 1, pid: 5000 })),
                transcript(
                    1,
                    vec![
                        json!({"event": "conversation", "conversation": {"id": CONVERSATION, "cwd": "/home/u/src", "continuation": "resume_and_load", "fork": true}}),
                        ready(),
                        added(1, text_entry("user", "Say one")),
                        added(2, text_entry("agent", "One")),
                        added(3, pointed_user("Say two", "before:9a4c5158", "fork_and_rewind")),
                        added(4, text_entry("agent", "Two")),
                        added(5, pointed_user("Say three", "before:01a26784", "fork")),
                    ],
                ),
                s(client::ToClient::ReplayEnd(client::SessionRef { session: 1 })),
                transcript(1, vec![json!({"event": "pointed", "id": 5})]),
            ],
        },
        Transcript {
            name: "client-agent-index",
            protocol: Protocol::Client4,
            about: "Protocol 4 with an agent's index: a choosing agent's AGENT_LIST is answered with index and rows saying each state, whether archived, and when last prompted; an archived list asks with archived; AGENT_ARCHIVE archives and unarchives, AGENT_RENAME renames, and an archive of the session's own conversation is refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_manage(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                list(2, 1, None),
                index_page(
                    2,
                    1,
                    vec![
                        indexed("sess-3c", "Port the parser", false, Some(client::RowState::Running), Some("2026-12-11T23:58:32.697Z")),
                        indexed("sess-3d", "Fix the upload test", false, Some(client::RowState::Idle), None),
                        indexed("sess-3e", "Write the docs", false, Some(client::RowState::NeedsInput), None),
                        indexed("sess-3f", "Review the PR", false, Some(client::RowState::Reviewing), None),
                        indexed("sess-40", "Run the suite", false, Some(client::RowState::Failed), None),
                        indexed("sess-44", "Plan the port", false, None, Some("2026-12-10T08:00:00.000Z")),
                    ],
                ),
                c(client::ToCore::AgentList(client::AgentList {
                    req: 3,
                    session: 1,
                    cursor: None,
                    archived: true,
                })),
                index_page(3, 1, vec![indexed("sess-31", "Old spike", true, Some(client::RowState::Idle), None)]),
                archive(4, 1, "sess-3d", true),
                ok(4),
                archive(5, 1, "sess-31", false),
                ok(5),
                rename(6, 1, "sess-3c", "Port the lexer"),
                ok(6),
                archive(7, 1, "sess-3c", true),
                error(Some(7), Some(1), "session 1: another archive or rename is out"),
            ],
        },
        Transcript {
            name: "client-agent-manage-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_REWIND, AGENT_FORK, AGENT_ARCHIVE or AGENT_RENAME is refused, and a protocol 3 WELCOME takes none of them.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                rewind(2, 2, 3),
                error(Some(2), Some(2), "AGENT_REWIND needs client protocol 4"),
                fork(3, 2, None),
                error(Some(3), Some(2), "AGENT_FORK needs client protocol 4"),
                archive(4, 2, "sess-3c", true),
                error(Some(4), Some(2), "AGENT_ARCHIVE needs client protocol 4"),
                rename(5, 2, "sess-3c", "T"),
                error(Some(5), Some(2), "AGENT_RENAME needs client protocol 4"),
            ],
        },
    ]
}

fn retry(req: u64, session: u32, entry: u64) -> Step {
    c(client::ToCore::AgentRetry(client::AgentRetry { req, session, entry }))
}

/// A failure entry's or revision's record of incident `t1:error`.
fn failure_record(revision: u64, severity: &str, title: &str) -> serde_json::Value {
    json!({"incident": "t1:error", "revision": revision, "category": "service", "severity": severity,
        "title": title, "actions": ["retry", "new_session"]})
}

/// Added by `agents-air-extensions`, within protocol 4 before it shipped
/// (its design decisions 7, 8, 11, 13 and 14).
fn air_transcripts() -> Vec<Transcript> {
    let mut failure_entry = failure_record(1, "warning", "Retrying Claude, attempt 1 of 10.");
    failure_entry["type"] = json!("failure");
    vec![
        Transcript {
            name: "client-agent-air",
            protocol: Protocol::Client4,
            about: "Protocol 4 with AIR's records: a session started with predicted prompts off; a turn fails with a failure entry that is revised; AGENT_RETRY sends user entry 1 again and is answered OK, then refused while the turn runs and for an entry that isn't a user entry; a compaction entry grows and completes; a predicted prompt is set and cleared.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/air.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Claude".into()),
                    suggestions: client::Suggestions::Off,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "Write notes.md"),
                ok(2),
                transcript(
                    1,
                    vec![added(1, text_entry("user", "Write notes.md")), turn(json!({"turn": "working"}))],
                ),
                transcript(1, vec![added(2, failure_entry)]),
                transcript(
                    1,
                    vec![
                        json!({"event": "revised", "id": 2,
                            "failure": failure_record(2, "error", "Claude is overloaded.")}),
                        turn(json!({"turn": "failed", "message": "Claude is overloaded."})),
                    ],
                ),
                retry(3, 1, 1),
                ok(3),
                transcript(
                    1,
                    vec![added(3, text_entry("user", "Write notes.md")), turn(json!({"turn": "working"}))],
                ),
                retry(4, 1, 1),
                error(Some(4), Some(1), "session 1: a turn is running"),
                retry(5, 1, 2),
                error(Some(5), Some(1), "session 1: entry 2 isn't a user entry"),
                transcript(
                    1,
                    vec![
                        added(4, json!({"type": "compaction", "compaction": "c1",
                            "status": {"status": "in_progress"}, "summary": ""})),
                        json!({"event": "appended", "id": 4, "text": "The user asked for notes.md."}),
                        json!({"event": "compacted", "id": 4, "status": {"status": "completed"},
                            "facts": {"trigger": {"trigger": "automatic"}, "before": 180000, "after": 42000}}),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                        json!({"event": "suggested", "text": "Run the tests"}),
                    ],
                ),
                transcript(1, vec![json!({"event": "suggested"})]),
            ],
        },
        Transcript {
            name: "client-agent-suggestions-off",
            protocol: Protocol::Client4,
            about: "Protocol 4 with predicted prompts off when a conversation is chosen and when an ended agent is run again: AGENT_CHOOSE and AGENT_RESTART carry suggestions off.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/list.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    start: Some(client::SpawnStart::Choose),
                    suggestions: client::Suggestions::Off,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![json!({"event": "agent", "state": {"agent": "choosing"}})]),
                c(client::ToCore::AgentChoose(client::AgentChoose {
                    req: 2,
                    session: 1,
                    conversation: Some(CONVERSATION.into()),
                    suggestions: client::Suggestions::Off,
                    kept: Vec::new(),
                })),
                ok(2),
                transcript(1, vec![conversation("resume"), ready()]),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "code": 1, "stderr": ""}})],
                ),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 3,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/list.script".into()],
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    terminals: false,
                    suggestions: client::Suggestions::Off,
                    alone: false,
                    billing: client::BillingSetting::Auto,
                    tools: false,
                })),
                ok(3),
                transcript(1, vec![ready()]),
            ],
        },
        Transcript {
            name: "client-agent-retry-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_RETRY is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                retry(2, 2, 1),
                error(Some(2), Some(2), "AGENT_RETRY needs client protocol 4"),
            ],
        },
    ]
}

/// OpenSpec change `agents-air-extensions`, task 1.8: every `SPAWN_AGENT`,
/// `AGENT_CHOOSE` and `AGENT_RESTART` in the fixtures from before it
/// decodes with predicted prompts on.
#[test]
fn the_older_fixtures_decode_with_predicted_prompts_on() {
    let air = ["client-agent-air", "client-agent-suggestions-off", "client-agent-retry-old-client"];
    let mut seen = 0usize;
    for (transcript, text) in read_fixtures().into_iter().filter(|(transcript, _)| !air.contains(&transcript.name)) {
        for step in parse(&transcript, &text) {
            let suggestions = match step {
                Step::Client(client::ToCore::SpawnAgent(spawn)) => spawn.suggestions,
                Step::Client(client::ToCore::AgentChoose(choose)) => choose.suggestions,
                Step::Client(client::ToCore::AgentRestart(restart)) => restart.suggestions,
                _ => continue,
            };
            assert_eq!(suggestions, client::Suggestions::On, "{}", transcript.name);
            seen += 1;
        }
    }
    assert!(seen > 10, "only {seen} requests were checked");
}

fn dismiss_plan(req: u64, session: u32, plan: Option<&str>) -> Step {
    c(client::ToCore::AgentDismissPlan(client::AgentDismissPlan {
        req,
        session,
        plan: plan.map(Into::into),
    }))
}

/// A checklist plan event of `id`, its one item at `status`.
fn plan_event(id: &str, status: &str) -> serde_json::Value {
    json!({"event": "plan", "plan": {"id": id, "body": {"type": "items", "items": [
        {"text": "Fix it", "status": {"status": status}, "priority": {"priority": "medium"}}
    ]}}})
}

/// Added by `agents-plans`, within protocol 4 before it shipped (its
/// design decisions 3, 4 and 12).
fn plan_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-plans",
            protocol: Protocol::Client4,
            about: "Protocol 4 with plans: the agent's unnamed plan and a named one arrive and change; one is dismissed by id and the rest all at once, each answered OK with its removal, and a dismissal with none left is refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_scripted(1, "/home/u/plan.script"),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume"), ready()]),
                transcript(1, vec![plan_event("", "in_progress")]),
                transcript(
                    1,
                    vec![json!({"event": "plan", "plan": {"id": "design", "body":
                        {"type": "markdown", "text": "# Migration", "path": "/home/u/src/PLAN.md"}}})],
                ),
                transcript(1, vec![plan_event("", "completed")]),
                dismiss_plan(2, 1, Some("design")),
                ok(2),
                transcript(1, vec![json!({"event": "plan_removed", "id": "design"})]),
                dismiss_plan(3, 1, Some("design")),
                error(Some(3), Some(1), "session 1: the session has no plan \"design\""),
                dismiss_plan(4, 1, None),
                ok(4),
                transcript(1, vec![json!({"event": "plan_removed", "id": ""})]),
                dismiss_plan(5, 1, None),
                error(Some(5), Some(1), "session 1: the session has no plan"),
            ],
        },
        Transcript {
            name: "client-agent-dismiss-plan-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_DISMISS_PLAN is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                dismiss_plan(2, 2, None),
                error(Some(2), Some(2), "AGENT_DISMISS_PLAN needs client protocol 4"),
            ],
        },
    ]
}

/// Transcripts added by `agents-client-terminals`, within client protocol
/// 4 and H1 3 before they shipped (its design decision 11).
fn client_terminal_transcripts() -> Vec<Transcript> {
    let command_meta = |agent: &str| {
        json!({
            "agent": agent,
            "command": "cargo test",
            "cwd": "/home/u/src",
            "key": "5e0d",
            "owner": "",
            "policy": "kill",
            "scrollback": 0,
        })
    };
    vec![
        Transcript {
            name: "client-agent-terminals",
            protocol: Protocol::Client4,
            about: "Protocol 4 with terminals: an agent session started with terminals offered, its agent exiting, and the conversation continued with terminals still offered.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/terminals.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    terminals: true,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 2,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/terminals.script".into()],
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    terminals: true,
                    suggestions: client::Suggestions::On,
                    alone: false,
                    billing: client::BillingSetting::Auto,
                    tools: false,
                })),
                ok(2),
            ],
        },
        Transcript {
            name: "holder-agent-command",
            protocol: Protocol::Holder,
            about: "H1 version 3: a core runs a command for an agent as a PTY session whose meta names the agent's key; the next core adopts the holder and hangs that session up.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 1,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4242,
                        previous: Previous::None,
                        sessions: Vec::new(),
                    })),
                    ch(holder::ToHolder::Spawn(holder::Spawn {
                        session: 2,
                        command: Some("cargo".into()),
                        args: vec!["test".into()],
                        cwd: Some("/home/u/src".into()),
                        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                        cols: 160,
                        rows: 50,
                        cell_w: 0,
                        cell_h: 0,
                        meta: command_meta("9f2c41d0"),
                    })),
                    h(holder::ToCore::Spawned(holder::Spawned {
                        session: 2,
                        pid: 5010,
                    })),
                    h(holder::ToCore::Output(holder::Data {
                        session: 2,
                        bytes: b"running 3 tests\r\n".to_vec(),
                    })),
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4242,
                        previous: Previous::Crash,
                        sessions: vec![holder::HeldSession {
                            session: 2,
                            pid: 5010,
                            cols: 160,
                            rows: 50,
                            exit: None,
                            meta: command_meta("9f2c41d0"),
                            truncated: false,
                            mode: holder::SpawnMode::Pty,
                        }],
                    })),
                ],
                adopted(2, b"", b"running 3 tests\r\n", 16),
                vec![
                    ch(holder::ToHolder::Hangup(holder::SessionRef { session: 2 })),
                    h(holder::ToCore::Exited(holder::Exited {
                        session: 2,
                        code: None,
                    })),
                ],
            ]
            .concat(),
        },
    ]
}

fn begin(req: u64, session: u32, kind: client::UploadKind, name: &str, bytes: usize) -> Step {
    c(client::ToCore::AgentUploadBegin(client::AgentUploadBegin {
        req,
        session,
        upload: req,
        kind,
        name: name.into(),
        bytes: bytes as u64,
        acks: false,
    }))
}

fn chunk(session: u32, upload: u64, data: &[u8]) -> Step {
    c(client::ToCore::AgentUploadChunk(client::AgentUploadChunk {
        session,
        upload,
        data: data.to_vec(),
    }))
}

fn end(req: u64, session: u32, upload: u64) -> Step {
    c(client::ToCore::AgentUploadEnd(client::AgentUploadEnd { req, session, upload }))
}

/// A text uploaded whole in one piece (`agents-prompt-images`): its begin
/// as request `req` (and upload `req`), its piece and its end as `req + 1`,
/// each answered `OK`.
fn attach(req: u64, session: u32, name: &str, text: &str) -> Vec<Step> {
    vec![
        begin(req, session, client::UploadKind::Text, name, text.len()),
        ok(req),
        chunk(session, req, text.as_bytes()),
        end(req + 1, session, req),
        ok(req + 1),
    ]
}

fn read(req: u64, session: u32, id: u64, offset: u64) -> Step {
    read_of(client::KeptStore::Attachments, req, session, id, offset)
}

fn read_of(store: client::KeptStore, req: u64, session: u32, id: u64, offset: u64) -> Step {
    c(client::ToCore::AgentReadAttachment(client::AgentReadAttachment { req, session, store, id, offset, length: None, within: None }))
}

fn piece(req: u64, session: u32, id: u64, offset: u64, total: usize, data: &[u8]) -> Step {
    s(client::ToClient::Attachment(client::AttachmentPiece {
        req,
        session,
        id,
        offset,
        total: total as u64,
        data: data.to_vec(),
    }))
}

fn prompt_with(req: u64, session: u32, text: &str, attachments: Vec<client::PromptAttachment>) -> Step {
    c(client::ToCore::AgentPrompt(client::AgentPrompt {
        attachments,
        ..client::AgentPrompt::text(req, session, text)
    }))
}

fn link(path: &str, name: &str) -> client::PromptAttachment {
    client::PromptAttachment::Link {
        path: path.into(),
        name: name.into(),
        at: None,
    }
}

fn upload(upload: u64) -> client::PromptAttachment {
    client::PromptAttachment::Upload { upload, at: None }
}

fn upload_at(upload: u64, at: u64) -> client::PromptAttachment {
    client::PromptAttachment::Upload { upload, at: Some(at) }
}

/// Transcripts added by `agents-prompt-context`, within protocol 4 before
/// it shipped (its design decision 3).
fn attachment_transcripts() -> Vec<Transcript> {
    let output = "test result: FAILED. 1 passed; 1 failed\n";
    vec![
        Transcript {
            name: "client-agent-attachments",
            protocol: Protocol::Client4,
            about: "Protocol 4 with attachments: an agent session started with its attachments directory and keep time, a command's output uploaded and sent with a link, the user entry holding both references, the kept text read back, and a prompt with an attachment queued during a turn and sent after it.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/attach.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    attachments_dir: Some("~/brindle-attachments".into()),
                    attachments_keep_days: Some(7),
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
            ]
            .into_iter()
            .chain(attach(2, 1, "cargo test", output))
            .chain([
                prompt_with(4, 1, "why does this fail?", vec![upload(2), link("src/main.rs", "main.rs")]),
                ok(4),
                transcript(
                    1,
                    vec![
                        added(
                            1,
                            json!({"type": "user", "text": "why does this fail?", "attachments": [
                                {"kind": "text", "id": 1, "name": "cargo test", "bytes": output.len()},
                                {"kind": "link", "path": "src/main.rs", "name": "main.rs"},
                            ]}),
                        ),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                read(5, 1, 1, 0),
                piece(5, 1, 1, 0, output.len(), output.as_bytes()),
            ])
            .chain(attach(6, 1, "output from zsh", "warning: unused\n"))
            .chain([
                prompt_with(8, 1, "and this?", vec![upload(6)]),
                ok(8),
                transcript(
                    1,
                    vec![queue(json!({"slot": "waiting", "text": "and this?", "attachments": [
                        {"kind": "text", "id": 2, "name": "output from zsh", "bytes": 16},
                    ]}))],
                ),
                transcript(
                    1,
                    vec![
                        added(2, text_entry("agent", "The second test expects 3.")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                        queue(json!({"slot": "empty"})),
                        added(
                            3,
                            json!({"type": "user", "text": "and this?", "attachments": [
                                {"kind": "text", "id": 2, "name": "output from zsh", "bytes": 16},
                            ]}),
                        ),
                        turn(json!({"turn": "working"})),
                    ],
                ),
            ])
            .collect(),
        },
        Transcript {
            name: "client-agent-attachments-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 with attachments: an upload number used twice, a prompt naming an upload the connection doesn't hold, a ninth attachment, a refused prompt's upload removed with it, and a read of an attachment the session doesn't keep.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
            ]
            .into_iter()
            .chain(attach(2, 1, "cargo test", "ok\n"))
            .chain([
                c(client::ToCore::AgentUploadBegin(client::AgentUploadBegin {
                    req: 4,
                    session: 1,
                    upload: 2,
                    kind: client::UploadKind::Text,
                    name: "cargo test".into(),
                    bytes: 3,
                    acks: false,
                })),
                error(Some(4), Some(1), "session 1: upload 2 is already on this connection"),
                prompt_with(5, 1, "hi", vec![upload(7)]),
                error(Some(5), Some(1), "session 1: this connection holds no upload 7"),
                prompt_with(6, 1, "hi", vec![link("a", "a"); 9]),
                error(Some(6), Some(1), "session 1: a prompt takes at most 8 attachments, not 9"),
                prompt_with(7, 1, "hi", vec![upload(2)]),
                error(Some(7), Some(1), "session 1: the agent isn't ready"),
                prompt_with(8, 1, "hi", vec![upload(2)]),
                error(Some(8), Some(1), "session 1: this connection holds no upload 2"),
                read(9, 1, 3, 0),
                error(Some(9), Some(1), "session 1: the session keeps no attachment 3"),
            ])
            .collect(),
        },
        upload_transcript(),
        placed_transcript(),
    ]
}

/// Added by `agents-prompt-paste-attachment` (its design decision 6), within
/// protocol 4 by the user's rule: a prompt's attachment with a place in its
/// text, in the entry and in the slot, and a place that isn't in the text
/// refused, its upload removed with the prompt.
fn placed_transcript() -> Transcript {
    let pasted = "1\n2\n3\n";
    let look = json!([{"kind": "text", "id": 1, "name": "pasted text", "bytes": pasted.len(), "at": 8}]);
    let then = json!([
        {"kind": "text", "id": 2, "name": "pasted text", "bytes": pasted.len(), "at": 6},
        {"kind": "link", "path": "src/main.rs", "name": "main.rs"},
    ]);
    Transcript {
        name: "client-agent-attach-placed",
        protocol: Protocol::Client4,
        about: "Protocol 4 with an attachment's place in the prompt's text: a pasted text uploaded and sent at byte 8, the user entry holding its place, the agent's reply saying the blocks it got in order, a second one queued with a place beside a link without one and sent with it, and a place past the text refused with nothing queued and its upload removed.",
        steps: vec![
            hello_4(TOKEN),
            welcome_4(),
            c(client::ToCore::SpawnAgent(client::SpawnAgent {
                req: 1,
                command: "fake-acp-agent".into(),
                cwd: Some("~/src".into()),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                ..Default::default()
            })),
            spawned(1, 1, 5000),
            transcript(1, vec![conversation("resume_and_load"), ready()]),
        ]
        .into_iter()
        .chain(attach(2, 1, "pasted text", pasted))
        .chain([
            prompt_with(4, 1, "look at  and fix it", vec![upload_at(2, 8)]),
            ok(4),
            transcript(
                1,
                vec![
                    added(1, json!({"type": "user", "text": "look at  and fix it", "attachments": look})),
                    turn(json!({"turn": "working"})),
                    added(2, text_entry("agent", "text \"look at \", resource \"1\\n2\\n3\\n\", text \" and fix it\"")),
                ],
            ),
        ])
        .chain(attach(5, 1, "pasted text", pasted))
        .chain([
            prompt_with(7, 1, "then: ", vec![upload_at(5, 6), link("src/main.rs", "main.rs")]),
            ok(7),
            transcript(1, vec![queue(json!({"slot": "waiting", "text": "then: ", "attachments": then}))]),
            transcript(
                1,
                vec![
                    turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    queue(json!({"slot": "empty"})),
                    added(3, json!({"type": "user", "text": "then: ", "attachments": then})),
                    turn(json!({"turn": "working"})),
                ],
            ),
        ])
        .chain(attach(8, 1, "pasted text", pasted))
        .chain([
            prompt_with(10, 1, "hi", vec![upload_at(8, 9)]),
            error(Some(10), Some(1), "session 1: an attachment's place 9 isn't in the prompt's text"),
            prompt_with(11, 1, "hi", vec![upload(8)]),
            error(Some(11), Some(1), "session 1: this connection holds no upload 8"),
        ])
        .collect(),
    }
}

/// A PNG's signature, then bytes counted from 8, so each piece is told
/// apart.
fn png_bytes(len: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..len).map(|at| at as u8).collect();
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes
}

/// Added by `agents-prompt-images` (design decision 3), within protocol 4
/// before it shipped: an image in three pieces, its type checked against
/// its bytes, the bounds and each way an upload fails, and a kept image
/// read back in pieces.
fn upload_transcript() -> Transcript {
    // Pieces of 16 bytes keep the fixture readable; a piece of the
    // largest size is pinned by `client.rs`'s unit tests.
    const PIECE: usize = 16;
    let image = png_bytes(PIECE * 2 + 5);
    let (first, rest) = image.split_at(PIECE);
    let (second, third) = rest.split_at(PIECE);
    let image_begin = |req, kind, bytes| {
        c(client::ToCore::AgentUploadBegin(client::AgentUploadBegin {
            req,
            session: 1,
            upload: req,
            kind,
            name: "shot.png".into(),
            bytes,
            acks: false,
        }))
    };
    Transcript {
        name: "client-agent-uploads",
        protocol: Protocol::Client4,
        about: "Protocol 4 with uploads in pieces: an image sent as a start, three pieces and an end and named by a prompt, the bounds checked at the start, a second upload while one is in progress, a short upload, one past its length, bytes that aren't its type or aren't text, an end of an upload that already ended, and the image read back a piece at a time.",
        steps: vec![
            hello_4(TOKEN),
            welcome_4(),
            c(client::ToCore::SpawnAgent(client::SpawnAgent {
                req: 1,
                command: "fake-acp-agent".into(),
                cwd: Some("~/src".into()),
                policy: Policy::Detach,
                profile: Some("Agent".into()),
                ..Default::default()
            })),
            spawned(1, 1, 5000),
            transcript(1, vec![conversation("resume_and_load"), ready()]),
            image_begin(2, client::UploadKind::Png, image.len() as u64),
            ok(2),
            chunk(1, 2, first),
            chunk(1, 2, second),
            chunk(1, 2, third),
            end(3, 1, 2),
            ok(3),
            prompt_with(4, 1, "what is wrong here?", vec![upload(2)]),
            ok(4),
            transcript(
                1,
                vec![
                    added(
                        1,
                        json!({"type": "user", "text": "what is wrong here?", "attachments": [
                            {"kind": "image", "id": 1, "name": "shot.png", "type": "png", "bytes": image.len()},
                        ]}),
                    ),
                    turn(json!({"turn": "working"})),
                ],
            ),
            // The core answers a read with up to MAX_PIECE bytes, so this
            // image comes back whole; a read from its end gets none.
            read(5, 1, 1, 0),
            piece(5, 1, 1, 0, image.len(), &image),
            read(6, 1, 1, PIECE as u64),
            piece(6, 1, 1, PIECE as u64, image.len(), &image[PIECE..]),
            read(7, 1, 1, image.len() as u64),
            piece(7, 1, 1, image.len() as u64, image.len(), b""),
            image_begin(8, client::UploadKind::Text, 6 * 1024 * 1024),
            error(Some(8), Some(1), "session 1: the attached text is 6291456 bytes, over the limit of 5242880 (5 MiB)"),
            image_begin(9, client::UploadKind::Jpeg, 5 * 1024 * 1024 + 1),
            error(Some(9), Some(1), "session 1: the attached image is 5242881 bytes, over the limit of 5242880 (5 MiB)"),
            image_begin(10, client::UploadKind::Gif, 2 * 1024 * 1024),
            ok(10),
            image_begin(11, client::UploadKind::Webp, 12),
            error(Some(11), Some(1), "session 1: upload 10 is still being sent on this connection; one upload goes at a time"),
            chunk(1, 10, b"GIF89a"),
            end(12, 1, 10),
            error(Some(12), Some(1), "session 1: upload 10 is incomplete: 6 of its 2097152 bytes arrived"),
            image_begin(13, client::UploadKind::Png, 8),
            ok(13),
            chunk(1, 13, b"\x89PNG\r\n\x1a\n!"),
            end(14, 1, 13),
            error(Some(14), Some(1), "session 1: upload 13 got more than its 8 bytes"),
            image_begin(15, client::UploadKind::Png, 4),
            ok(15),
            chunk(1, 15, b"\xff\xd8\xff\xe0"),
            end(16, 1, 15),
            error(Some(16), Some(1), "session 1: upload 15's bytes are a JPEG image, not a PNG"),
            begin(17, 1, client::UploadKind::Text, "a.bin", 2),
            ok(17),
            chunk(1, 17, b"\xff\xfe"),
            end(18, 1, 17),
            error(Some(18), Some(1), "session 1: upload 17 isn't text: its bytes aren't UTF-8"),
            begin(19, 1, client::UploadKind::Text, "notes", 3),
            ok(19),
            chunk(1, 19, b"ok\n"),
            end(20, 1, 19),
            ok(20),
            end(21, 1, 19),
            error(Some(21), Some(1), "session 1: upload 19 has already ended, so it is dropped"),
        ],
    }
}

fn find(req: u64, session: u32, query: &str) -> Step {
    c(client::ToCore::AgentFindFiles(client::AgentFindFiles {
        req,
        session,
        query: query.into(),
    }))
}

fn found(req: u64, session: u32, query: &str, paths: &[&str], partial: bool) -> Step {
    s(client::ToClient::AgentFiles(client::AgentFiles {
        req,
        session,
        query: query.into(),
        paths: paths.iter().map(|path| path.to_string()).collect(),
        partial,
    }))
}

/// A protocol 4 `WELCOME` that offers file searches.
fn welcome_4_files() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: false,
        clear: false,
        usage: false,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

/// Transcripts added by `agents-file-mentions`, within protocol 4 before
/// it shipped (its design decision 10).
fn file_search_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-find-files",
            protocol: Protocol::Client4,
            about: "Protocol 4 file searches: a core that offers them in its WELCOME, a search of an agent session's directory answered best first, an empty query, one that matches nothing, and one a bound stopped early.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_files(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                find(2, 1, "ma"),
                found(2, 1, "ma", &["src/main.rs", "docs/main.md", "src/agent/mail.rs"], false),
                find(3, 1, ""),
                found(3, 1, "", &["Cargo.toml", "README.md", "src/main.rs"], false),
                find(4, 1, "zzz"),
                found(4, 1, "zzz", &[], false),
                find(5, 1, "lib"),
                found(5, 1, "lib", &["src/lib.rs"], true),
            ],
        },
        Transcript {
            name: "client-agent-find-files-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 file searches refused: a query past its bound, a session not attached to the client, a terminal session, too many searches at once, and a working directory that can't be read.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_files(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                find(2, 1, &"a".repeat(300)),
                error(Some(2), Some(1), "session 1: a file search takes a query of at most 256 bytes, not 300"),
                find(3, 9, "ma"),
                error(Some(3), Some(9), "no session 9"),
                c(client::ToCore::Spawn(client::Spawn {
                    req: 4,
                    command: Some("/bin/bash".into()),
                    args: Vec::new(),
                    cwd: Some("/home/u".into()),
                    env: BTreeMap::new(),
                    cols: 80,
                    rows: 24,
                    cell_w: 9,
                    cell_h: 18,
                    scrollback: 1000,
                    policy: Policy::Kill,
                    profile: None,
                    cwd_required: false,
                })),
                spawned(4, 2, 5001),
                find(5, 2, "ma"),
                error(Some(5), Some(2), "session 2 is not an agent session"),
                find(6, 1, "ma"),
                error(Some(6), Some(1), "session 1: too many file searches are running"),
                find(7, 1, "ma"),
                error(
                    Some(7),
                    Some(1),
                    "session 1: can't read the session's directory /home/u/src: No such file or directory (os error 2)",
                ),
            ],
        },
        Transcript {
            name: "client-agent-find-files-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_FIND_FILES is refused, and a protocol 3 WELCOME offers no file searches.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                find(2, 2, "ma"),
                error(Some(2), Some(2), "AGENT_FIND_FILES needs client protocol 4"),
            ],
        },
    ]
}

fn find_dirs(req: u64, check: &[&str], complete: Option<&str>) -> Step {
    c(client::ToCore::FindDirs(client::FindDirs {
        req,
        check: check.iter().map(|path| path.to_string()).collect(),
        complete: complete.map(str::to_string),
    }))
}

fn dirs(
    req: u64,
    checked: &[Option<&str>],
    complete: Option<(&str, Option<&str>, &[&str], bool)>,
) -> Step {
    s(client::ToClient::Dirs(client::Dirs {
        req,
        checked: checked.iter().map(|dir| dir.map(str::to_string)).collect(),
        complete: complete.map(|(path, dir, names, partial)| client::DirCompletion {
            path: path.into(),
            dir: dir.map(str::to_string),
            names: names.iter().map(|name| name.to_string()).collect(),
            partial,
        }),
    }))
}

/// A protocol 4 `WELCOME` that offers directory lookups.
fn welcome_4_dirs() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: true,
        find_dirs: true,
        clear: false,
        usage: false,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

/// Transcripts added by `agents-directory-picker`, within protocol 4
/// before it shipped (its design decision 6).
fn directory_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-find-dirs",
            protocol: Protocol::Client4,
            about: "Protocol 4 directory lookups: a core that offers them in its WELCOME, a check of two paths (one a directory, one not), a typed path's folders, the path naming a directory, and a read a bound stopped early.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_dirs(),
                find_dirs(1, &["/home/u/src", "~/gone"], None),
                dirs(1, &[Some("/home/u/src"), None], None),
                find_dirs(2, &[], Some("/home/u/s")),
                dirs(2, &[], Some(("/home/u/s", None, &["Sites", "src"], false))),
                find_dirs(3, &[], Some("~/src/")),
                dirs(3, &[], Some(("~/src/", Some("/home/u/src"), &["api", "web"], false))),
                find_dirs(4, &["/srv"], Some("/srv/a")),
                dirs(4, &[Some("/srv")], Some(("/srv/a", None, &["app"], true))),
            ],
        },
        Transcript {
            name: "client-find-dirs-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 directory lookups refused: a request with neither field, a relative path, too many checks, a fifth lookup at once, and a folder that can't be read.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_dirs(),
                find_dirs(1, &[], None),
                error(Some(1), None, "a directory lookup needs a path to check or complete"),
                find_dirs(2, &[], Some("src/api")),
                error(Some(2), None, "src/api isn't an absolute path"),
                find_dirs(3, &["/a"; 33], None),
                error(Some(3), None, "a directory lookup checks at most 32 paths, not 33"),
                find_dirs(4, &[], Some("/home/u/s")),
                error(Some(4), None, "too many directory lookups are running"),
                find_dirs(5, &[], Some("/root/s")),
                error(Some(5), None, "can't read /root: Permission denied (os error 13)"),
            ],
        },
        Transcript {
            name: "client-find-dirs-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending FIND_DIRS is refused, and a protocol 3 WELCOME offers no directory lookups.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                find_dirs(2, &["/home/u"], None),
                error(Some(2), None, "FIND_DIRS needs client protocol 4"),
            ],
        },
        Transcript {
            name: "client-spawn-agent-cwd-required",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN_AGENT with a required directory: one that is a directory starts the agent there, one that isn't is refused naming it, and nothing is started.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4_dirs(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/src".into()),
                    cwd_required: true,
                    policy: Policy::Detach,
                    ..Default::default()
                })),
                spawned(1, 1, 5000),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 2,
                    command: "fake-acp-agent".into(),
                    cwd: Some("/home/u/gone".into()),
                    cwd_required: true,
                    policy: Policy::Detach,
                    ..Default::default()
                })),
                error(Some(2), None, "/home/u/gone isn't a directory"),
            ],
        },
    ]
}

/// A terminal `SPAWN` of the login shell in `cwd`, required when `required`
/// (`profiles-ask-directory`).
fn spawn_in(req: u64, cwd: &str, required: bool) -> Step {
    c(client::ToCore::Spawn(client::Spawn {
        cwd: Some(cwd.into()),
        cwd_required: required,
        ..spawn_message(req, "/bin/bash", Policy::Kill)
    }))
}

/// Transcripts added by `profiles-ask-directory`, amending the released
/// protocol 4 in place (its design decision 5): `SPAWN`'s `cwd_required`.
fn required_directory_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-spawn-cwd-required",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN with a required directory that is one: the field is set only when true, and the shell starts there.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_in(1, "/srv/app", true),
                spawned(1, 1, 5000),
                spawn_in(2, "/srv/app", false),
                spawned(2, 2, 5001),
            ],
        },
        Transcript {
            name: "client-spawn-cwd-required-missing",
            protocol: Protocol::Client4,
            about: "Protocol 4 SPAWN with a required directory that isn't one: refused with an ERROR naming it, and no session is started.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_in(1, "/srv/gone", true),
                error(Some(1), None, "/srv/gone isn't a directory here"),
            ],
        },
    ]
}

fn set_title(req: u64, session: u32, title: &str) -> Step {
    c(client::ToCore::AgentSetTitle(client::AgentSetTitle {
        req,
        session,
        title: title.into(),
    }))
}

/// The conversation of an agent that takes a title (`agents-session-info`),
/// titled `title` when given.
fn retitle_conversation(title: Option<&str>) -> serde_json::Value {
    let mut conversation = json!({"id": CONVERSATION, "cwd": "/home/u/src", "continuation": "resume", "retitle": true});
    if let Some(title) = title {
        conversation["title"] = json!(title);
    }
    json!({"event": "conversation", "conversation": conversation})
}

/// A `SPAWN_AGENT` of the fake agent in `~/src`, script `script`.
fn spawn_scripted(req: u64, script: &str) -> Step {
    c(client::ToCore::SpawnAgent(client::SpawnAgent {
        req,
        command: "fake-acp-agent".into(),
        args: vec!["--script".into(), script.into()],
        cwd: Some("~/src".into()),
        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
        policy: Policy::Detach,
        profile: Some("Agent".into()),
        ..Default::default()
    }))
}

/// Added by `agents-session-info`, within protocol 4 before it shipped
/// (its design decisions 7 and 8).
fn title_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-set-title",
            protocol: Protocol::Client4,
            about: "Protocol 4 with titles: an agent that takes a title is renamed, its answer titling the conversation, and a rename to the current title is answered with nothing sent; then renames refused for a blank title and while one is unanswered, and the agent refusing one, which leaves a notice.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_scripted(1, "/home/u/title.script"),
                spawned(1, 1, 5000),
                transcript(1, vec![retitle_conversation(None), ready()]),
                set_title(2, 1, "Build"),
                ok(2),
                transcript(1, vec![retitle_conversation(Some("Build"))]),
                set_title(3, 1, "  Build "),
                ok(3),
                set_title(4, 1, " \t "),
                error(Some(4), Some(1), "session 1: the title is blank"),
                set_title(5, 1, "Release"),
                ok(5),
                set_title(6, 1, "Deploy"),
                error(
                    Some(6),
                    Some(1),
                    "session 1: an earlier rename of the conversation hasn't been answered yet",
                ),
                transcript(
                    1,
                    vec![added(
                        1,
                        json!({"type": "notice", "level": "warning", "text": "the agent didn't rename the conversation to Release: title too long"}),
                    )],
                ),
            ],
        },
        Transcript {
            name: "client-agent-set-title-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 with titles: a rename refused for an agent that doesn't take a title.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_scripted(1, "/home/u/turn.script"),
                spawned(1, 1, 5000),
                transcript(1, vec![conversation("resume"), ready()]),
                set_title(2, 1, "Build"),
                error(Some(2), Some(1), "session 1: the agent can't take a title"),
            ],
        },
        Transcript {
            name: "client-agent-set-title-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_SET_TITLE is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                set_title(2, 2, "Build"),
                error(Some(2), Some(2), "AGENT_SET_TITLE needs client protocol 4"),
            ],
        },
        Transcript {
            name: "client-agent-list-titled",
            protocol: Protocol::Client4,
            about: "Protocol 4 with titles: the session list gives a titled agent session's title, and none for an untitled one.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::List(client::Request { req: 1 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 1,
                    sessions: vec![
                        client::SessionInfo {
                            agent: Some(client::AgentInfo {
                                activity: client::AgentActivity::Done,
                                name: Some("fake-acp-agent".into()),
                                title: Some("Hello.txt file creation".into()),
                                updated_at: None,
                            }),
                            ..agent_info(2, client::AgentActivity::Done)
                        },
                        agent_info(3, client::AgentActivity::Idle),
                    ],
                })),
            ],
        },
        Transcript {
            name: "client-agent-list-updated",
            protocol: Protocol::Client4,
            about: "Protocol 4 with session details: the session list gives the time the agent last said its conversation changed, after its title, and none when it said none.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::List(client::Request { req: 1 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 1,
                    sessions: vec![
                        client::SessionInfo {
                            agent: Some(client::AgentInfo {
                                activity: client::AgentActivity::Done,
                                name: Some("fake-acp-agent".into()),
                                title: Some("Hello.txt file creation".into()),
                                updated_at: Some("2026-11-28T19:05:19.463Z".into()),
                            }),
                            ..agent_info(2, client::AgentActivity::Done)
                        },
                        agent_info(3, client::AgentActivity::Idle),
                    ],
                })),
            ],
        },
    ]
}

fn set_option(req: u64, session: u32, option: &str, value: client::OptionValue) -> Step {
    c(client::ToCore::AgentSetOption(client::AgentSetOption {
        req,
        session,
        option: option.into(),
        value,
    }))
}

fn choice_value(value: &str) -> client::OptionValue {
    client::OptionValue::Choice {
        value: value.into(),
    }
}

/// The fake agent's options in the options transcripts, with the mode, the
/// model and the fast toggle as given.
fn fake_options(mode: &str, model: &str, fast: bool) -> serde_json::Value {
    json!({"event": "options", "options": [
        {"id": "mode", "name": "Mode", "category": {"category": "mode"},
         "kind": {"control": "select", "current": mode, "choices": [
             {"value": "default", "name": "Default"},
             {"value": "plan", "name": "Plan", "description": "Plans before it edits"},
         ]}},
        {"id": "model", "name": "Model", "category": {"category": "model"},
         "kind": {"control": "select", "current": model, "choices": [
             {"value": "opus", "name": "Opus"},
             {"value": "sonnet", "name": "Sonnet"},
         ]}},
        {"id": "fast", "name": "Fast mode", "category": {"category": "other", "name": "speed"},
         "kind": {"control": "toggle", "on": fast}},
    ]})
}

/// Transcripts added by `agents-commands`, within protocol 4 before it
/// shipped (its design decisions 2 and 4).
fn options_transcripts() -> Vec<Transcript> {
    vec![
        // `agents-bounds-no-silent-loss` decision 11: protocol 4, amended
        // in place before it shipped.
        Transcript {
            name: "client-agent-commands-paged",
            protocol: Protocol::Client4,
            about: "Protocol 4 with lists in pages: an agent session's commands in two pages, then its options in two, the model option's choices continued on the second with more.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/long.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(
                    1,
                    vec![
                        json!({"event": "commands", "page": {"index": 0, "count": 2}, "commands": [
                            {"name": "compact", "description": "Summarize the conversation", "hint": "<instructions>"},
                        ]}),
                        json!({"event": "commands", "page": {"index": 1, "count": 2}, "commands": [
                            {"name": "review", "description": "Review the changes"},
                        ]}),
                        json!({"event": "options", "page": {"index": 0, "count": 2}, "options": [
                            {"id": "model", "name": "Model", "category": {"category": "model"},
                             "kind": {"control": "select", "current": "opus", "choices": [
                                 {"value": "opus", "name": "Opus", "description": "The largest model"},
                             ]}},
                        ]}),
                        json!({"event": "options", "page": {"index": 1, "count": 2},
                               "more": {"option": "model", "choices": [
                                   {"value": "sonnet", "name": "Sonnet", "description": "A balanced model"},
                               ]},
                               "options": [
                                   {"id": "fast", "name": "Fast mode", "category": {"category": "other", "name": "speed"},
                                    "kind": {"control": "toggle", "on": false}},
                               ]}),
                        ready(),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-set-option",
            protocol: Protocol::Client4,
            about: "Protocol 4 with options: an agent session's commands and options after its start, a model chosen, a toggle turned on, the mode changed with its notice, and a set naming the current value answered with nothing sent.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/options.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(
                    1,
                    vec![
                        json!({"event": "commands", "commands": [
                            {"name": "compact", "description": "Summarize the conversation", "hint": "<instructions>"},
                            {"name": "review", "description": "Review the changes"},
                        ]}),
                        conversation("resume_and_load"),
                        fake_options("default", "opus", false),
                        ready(),
                    ],
                ),
                set_option(2, 1, "model", choice_value("sonnet")),
                ok(2),
                transcript(1, vec![fake_options("default", "sonnet", false)]),
                set_option(3, 1, "fast", client::OptionValue::Toggle { on: true }),
                ok(3),
                transcript(1, vec![fake_options("default", "sonnet", true)]),
                set_option(4, 1, "mode", choice_value("plan")),
                ok(4),
                transcript(
                    1,
                    vec![
                        fake_options("plan", "sonnet", true),
                        added(1, notice("Mode: Plan")),
                    ],
                ),
                set_option(5, 1, "mode", choice_value("plan")),
                ok(5),
            ],
        },
        Transcript {
            name: "client-agent-set-option-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 with options: sets refused before the agent is ready, for an option the agent doesn't offer, for a choice it doesn't list and for the wrong kind of value, and while an earlier set is unanswered; then the agent refusing a set, which leaves a notice.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                set_option(2, 1, "mode", choice_value("plan")),
                error(Some(2), Some(1), "session 1: the agent isn't ready"),
                choose(3, 1, None),
                ok(3),
                transcript(
                    1,
                    vec![
                        conversation("resume_and_load"),
                        fake_options("default", "opus", false),
                        ready(),
                    ],
                ),
                set_option(4, 1, "speed", choice_value("fast")),
                error(Some(4), Some(1), "session 1: the agent offers no option \"speed\""),
                set_option(5, 1, "model", choice_value("gpt-5")),
                error(Some(5), Some(1), "session 1: option \"model\" offers no choice \"gpt-5\""),
                set_option(6, 1, "fast", choice_value("on")),
                error(Some(6), Some(1), "session 1: option \"fast\" offers no choice \"on\""),
                set_option(7, 1, "model", choice_value("sonnet")),
                ok(7),
                set_option(8, 1, "mode", choice_value("plan")),
                error(
                    Some(8),
                    Some(1),
                    "session 1: an earlier change of an option hasn't been answered yet",
                ),
                transcript(
                    1,
                    vec![added(
                        1,
                        json!({"type": "notice", "level": "warning", "text": "the agent didn't change Model to Sonnet: model unavailable"}),
                    )],
                ),
                set_option(9, 1, "mode", choice_value("plan")),
                ok(9),
            ],
        },
        Transcript {
            name: "client-agent-set-option-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_SET_OPTION is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                set_option(2, 2, "mode", choice_value("plan")),
                error(Some(2), Some(2), "AGENT_SET_OPTION needs client protocol 4"),
            ],
        },
        // `agents-option-defaults`, within protocol 4 before it shipped
        // (its design decisions 4 and 11).
        Transcript {
            name: "client-agent-starting-options",
            protocol: Protocol::Client4,
            about: "Protocol 4 with starting options: a spawn naming the model by its choice's name, the mode by category and an option the agent lacks; the model set first and the mode next before the agent is ready, a prompt meanwhile refused, the missing option a notice, then ready and a prompt taken.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/options.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    options: vec![
                        starting("mode", "plan"),
                        starting("model", "Sonnet"),
                        starting("speed", "fast"),
                    ],
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(
                    1,
                    vec![conversation("resume_and_load"), fake_options("default", "opus", false)],
                ),
                prompt(2, 1, "hi"),
                error(Some(2), Some(1), "session 1: the agent isn't ready"),
                transcript(1, vec![fake_options("default", "sonnet", false)]),
                transcript(
                    1,
                    vec![
                        fake_options("plan", "sonnet", false),
                        added(1, notice("Mode: Plan")),
                    ],
                ),
                transcript(
                    1,
                    vec![
                        added(
                            2,
                            json!({"type": "notice", "level": "warning", "text": "the profile's starting option \"speed\" isn't one the agent offers"}),
                        ),
                        ready(),
                    ],
                ),
                prompt(3, 1, "hi"),
                ok(3),
            ],
        },
        // `agents-option-restore-fresh`, within protocol 4 before it shipped
        // (its design decision 2).
        Transcript {
            name: "client-agent-kept-values",
            protocol: Protocol::Client4,
            about: "Protocol 4 with kept values: a spawn continuing a conversation in a new session, bringing the model and the mode it last had, the agent's answer with neither, the model set back first and the mode next, each said, then ready; then a choosing session's choice of the conversation bringing the model, set back before ready.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/options.script".into()],
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    conversation: Some(client::AgentConversation {
                        id: CONVERSATION.into(),
                        cwd: "/home/u/src".into(),
                        kept: vec![kept_choice("mode", "Mode", "plan", "Plan"), kept_choice("model", "Model", "sonnet", "Sonnet")],
                    }),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(
                    1,
                    vec![conversation("resume_and_load"), fake_options("default", "opus", false)],
                ),
                transcript(
                    1,
                    vec![
                        fake_options("default", "sonnet", false),
                        added(1, notice("the conversation's Model was set back to Sonnet, as Brindle last had it")),
                    ],
                ),
                transcript(
                    1,
                    vec![
                        fake_options("plan", "sonnet", false),
                        added(2, notice("the conversation's Mode was set back to Plan, as Brindle last had it")),
                        ready(),
                    ],
                ),
                spawn_choosing(2),
                spawned(2, 2, 5001),
                transcript(2, vec![choosing(None)]),
                c(client::ToCore::AgentChoose(client::AgentChoose {
                    req: 3,
                    session: 2,
                    conversation: Some(CONVERSATION.into()),
                    suggestions: client::Suggestions::On,
                    kept: vec![kept_choice("model", "Model", "sonnet", "Sonnet")],
                })),
                ok(3),
                transcript(
                    2,
                    vec![conversation("resume_and_load"), fake_options("default", "opus", false)],
                ),
                transcript(
                    2,
                    vec![
                        fake_options("default", "sonnet", false),
                        added(1, notice("the conversation's Model was set back to Sonnet, as Brindle last had it")),
                        ready(),
                    ],
                ),
            ],
        },
    ]
}

/// A kept value of select `id`, named `name`: the choice `value`, named
/// `shown`.
fn kept_choice(id: &str, name: &str, value: &str, shown: &str) -> client::KeptOption {
    client::KeptOption {
        id: id.into(),
        name: name.into(),
        value: client::OptionValue::Choice { value: value.into() },
        shown: shown.into(),
    }
}

/// A starting value of option `option`, the text `text`.
fn starting(option: &str, text: &str) -> client::StartingOption {
    client::StartingOption {
        option: option.into(),
        value: client::StartingValue::Text { text: text.into() },
    }
}

/// A `SPAWN_AGENT` of the fake agent in `~/src` that chooses before it
/// starts a conversation.
fn spawn_choosing(req: u64) -> Step {
    c(client::ToCore::SpawnAgent(client::SpawnAgent {
        req,
        command: "fake-acp-agent".into(),
        args: vec!["--script".into(), "/home/u/list.script".into()],
        cwd: Some("~/src".into()),
        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
        policy: Policy::Detach,
        profile: Some("Agent".into()),
        start: Some(client::SpawnStart::Choose),
        ..Default::default()
    }))
}

fn choosing(message: Option<&str>) -> serde_json::Value {
    match message {
        Some(message) => json!({"event": "agent", "state": {"agent": "choosing", "message": message}}),
        None => json!({"event": "agent", "state": {"agent": "choosing"}}),
    }
}

fn list(req: u64, session: u32, cursor: Option<&str>) -> Step {
    c(client::ToCore::AgentList(client::AgentList {
        req,
        session,
        cursor: cursor.map(str::to_owned),
        archived: false,
    }))
}

fn choose(req: u64, session: u32, conversation: Option<&str>) -> Step {
    c(client::ToCore::AgentChoose(client::AgentChoose {
        req,
        session,
        conversation: conversation.map(str::to_owned),
        suggestions: client::Suggestions::On,
        kept: Vec::new(),
    }))
}

fn listed(id: &str, title: Option<&str>, updated: Option<&str>) -> client::ListedConversation {
    client::ListedConversation {
        id: id.into(),
        title: title.map(str::to_owned),
        updated: updated.map(str::to_owned),
        ..Default::default()
    }
}

fn conversations(
    req: u64,
    session: u32,
    conversations: Vec<client::ListedConversation>,
    next: Option<&str>,
) -> Step {
    s(client::ToClient::AgentConversations(client::AgentConversations {
        req,
        session,
        conversations,
        next: next.map(str::to_owned),
        index: false,
    }))
}

/// Transcripts added by `agents-session-list`, within protocol 4 before it
/// shipped (its design decision 9).
fn session_list_transcripts() -> Vec<Transcript> {
    vec![
        Transcript {
            name: "client-agent-choose",
            protocol: Protocol::Client4,
            about: "Protocol 4 with listing: an agent session started to choose, two pages of its conversations, then one chosen, which the agent continues with its replay shown.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                list(2, 1, None),
                conversations(
                    2,
                    1,
                    vec![
                        listed("sess-9a", Some("Fix the upload test"), Some("2026-11-26T18:05:00Z")),
                        listed("sess-7f", None, None),
                    ],
                    Some("page-2"),
                ),
                list(3, 1, Some("page-2")),
                conversations(
                    3,
                    1,
                    vec![listed(CONVERSATION, Some("Add paging"), Some("2026-11-20T09:00:00.125Z"))],
                    None,
                ),
                choose(4, 1, Some(CONVERSATION)),
                ok(4),
                transcript(
                    1,
                    vec![
                        added(
                            1,
                            notice("this continues an earlier conversation; what follows is the agent's replay of it"),
                        ),
                        added(2, text_entry("user", "add paging")),
                        added(3, text_entry("agent", "Paging is in.")),
                        conversation("resume_and_load"),
                        ready(),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-choose-new",
            protocol: Protocol::Client4,
            about: "Protocol 4 with listing: a choosing agent with no conversations in its directory, and a new conversation chosen.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                list(2, 1, None),
                conversations(2, 1, vec![], None),
                choose(3, 1, None),
                ok(3),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
            ],
        },
        // `agents-bounds-no-silent-loss` decision 10: protocol 4, amended
        // in place before it shipped.
        Transcript {
            name: "client-agent-list-long-page",
            protocol: Protocol::Client4,
            about: "Protocol 4 with Brindle's list cursor: a reply whose next reads on through the agent's long page (its first 256 rows shown here as two), the rest of that page with a next naming the agent's next page, and a cursor no reply gave refused.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                list(2, 1, None),
                conversations(
                    2,
                    1,
                    vec![listed("sess-001", Some("Fix the upload test"), None), listed("sess-002", None, None)],
                    Some("b1:256:"),
                ),
                list(3, 1, Some("b1:256:")),
                conversations(3, 1, vec![listed("sess-257", None, Some("2026-11-20T09:00:00.125Z"))], Some("b1:0:page-2")),
                list(4, 1, Some("page-2")),
                error(Some(4), Some(1), "session 1: the cursor isn't one this session gave"),
            ],
        },
        Transcript {
            name: "client-agent-list-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 with listing: a prompt while choosing, a second list before the first is answered, the agent's error to a list, a refused choice returning to choosing with its message, a choice once ready, and a list from an agent that offers none.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                spawn_choosing(1),
                spawned(1, 1, 5000),
                transcript(1, vec![choosing(None)]),
                c(client::ToCore::AgentPrompt(client::AgentPrompt::text(2, 1, "hi"))),
                error(Some(2), Some(1), "session 1: the agent isn't ready"),
                list(3, 1, None),
                list(4, 1, None),
                error(Some(4), Some(1), "session 1: a list of conversations is already being answered"),
                error(
                    Some(3),
                    Some(1),
                    "session 1: the agent couldn't list its conversations: index unavailable",
                ),
                choose(5, 1, Some("sess-gone")),
                ok(5),
                transcript(1, vec![choosing(Some("no such session"))]),
                choose(6, 1, None),
                ok(6),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                choose(7, 1, None),
                error(Some(7), Some(1), "session 1: the agent isn't choosing"),
                list(8, 2, None),
                error(Some(8), Some(2), "session 2: the agent can't list conversations"),
            ],
        },
        Transcript {
            name: "client-agent-list-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_LIST and AGENT_CHOOSE is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                list(2, 2, None),
                error(Some(2), Some(2), "AGENT_LIST needs client protocol 4"),
                choose(3, 2, None),
                error(Some(3), Some(2), "AGENT_CHOOSE needs client protocol 4"),
            ],
        },
    ]
}

// Agent sessions: client protocol 4 and H1 version 3.

/// `value` with every object's keys inserted in sorted order, so it encodes
/// the same whether or not serde_json's `preserve_order` is on (see
/// client-layout).
fn sorted(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(object) => {
            let mut entries: Vec<(String, serde_json::Value)> = object.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            serde_json::Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, sorted(value)))
                    .collect(),
            )
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(sorted).collect())
        }
        other => other,
    }
}

/// A `TRANSCRIPT` of `events`, which are `brindle-transcript`'s protocol 4
/// forms (pinned in `transcript/tests/fixtures/v4/`).
fn transcript(session: u32, events: Vec<serde_json::Value>) -> Step {
    s(client::ToClient::Transcript(client::Transcript {
        session,
        thread: None,
        events: events.into_iter().map(sorted).collect(),
    }))
}

fn ok(req: u64) -> Step {
    s(client::ToClient::Ok(client::Request { req }))
}

fn hello_4(token: &str) -> Step {
    c(client::ToCore::Hello(client::Hello {
        min: 1,
        max: 4,
        client_version: "0.6.0".into(),
        client_token: token.into(),
        ..Default::default()
    }))
}

fn welcome_4() -> Step {
    s(client::ToClient::Welcome(client::Welcome {
        protocol: 4,
        core_version: "0.6.0".into(),
        core_build: "e4a3".into(),
        pid: 4242,
        holder_protocols: vec![3],
        find_files: false,
        find_dirs: false,
        clear: false,
        usage: false,
        manage: false,
        background: false,
        quota: false,
        git: false,
        home: None,
        send_now: false,
        paced: false,
        small_pictures: false,
        remote: false,
        rules: false,
    }))
}

fn prompt(req: u64, session: u32, text: &str) -> Step {
    c(client::ToCore::AgentPrompt(client::AgentPrompt::text(req, session, text)))
}

fn answer(req: u64, session: u32, entry: u64, option: Option<&str>) -> Step {
    c(client::ToCore::AgentPermission(client::AgentPermission {
        req,
        session,
        entry,
        option: option.map(Into::into),
        thread: None,
    }))
}

fn login(req: u64, session: u32, method: &str) -> Step {
    c(client::ToCore::AgentLogin(client::AgentLogin {
        req,
        session,
        method: method.into(),
    }))
}

/// The agent state "login required" with `message` and two `agent` methods.
fn login_required(message: &str) -> serde_json::Value {
    json!({"event": "agent", "state": {"agent": "login_required", "message": message, "methods": [
        {"id": "oauth-personal", "name": "Log in with Google", "kind": "agent"},
        {"id": "api-key", "name": "API Key", "description": "Use an API key", "kind": "agent"},
    ]}})
}

fn logging_in() -> serde_json::Value {
    json!({"event": "agent", "state": {"agent": "logging_in", "method": "oauth-personal", "name": "Log in with Google"}})
}

fn added(id: u64, entry: serde_json::Value) -> serde_json::Value {
    json!({"event": "added", "id": id, "entry": entry})
}

fn text_entry(kind: &str, text: &str) -> serde_json::Value {
    json!({"type": kind, "text": text})
}

fn turn(state: serde_json::Value) -> serde_json::Value {
    json!({"event": "turn", "state": state})
}

fn queue(slot: serde_json::Value) -> serde_json::Value {
    json!({"event": "queue", "slot": slot})
}

fn permission_entry(call: Option<&str>, title: &str) -> serde_json::Value {
    let mut entry = json!({
        "type": "permission",
        "title": title,
        "options": [
            {"id": "allow-once", "name": "Allow", "kind": "allow_once"},
            {"id": "reject-once", "name": "Reject", "kind": "reject_once"},
        ],
    });
    if let Some(call) = call {
        entry["call"] = json!(call);
    }
    entry
}

fn ready() -> serde_json::Value {
    json!({"event": "agent", "state": {"agent": "ready", "name": "fake-acp-agent", "version": "1.0.0"}})
}

/// The agent's ACP session id in the agent fixtures.
const CONVERSATION: &str = "sess-4f1c";
const KEY_2: &str = "0d7e3a91c4b25f68e1a9d0c3b7f24e85";

fn conversation(continuation: &str) -> serde_json::Value {
    json!({"event": "conversation", "conversation": {"id": CONVERSATION, "cwd": "/home/u/src", "continuation": continuation}})
}

fn notice(text: &str) -> serde_json::Value {
    json!({"type": "notice", "level": "info", "text": text})
}

const AGENT: &str = "fake-acp-agent --script /home/u/turn.script";

fn agent_info(session: u32, activity: client::AgentActivity) -> client::SessionInfo {
    client::SessionInfo {
        session,
        pid: 5000 + session,
        command: AGENT.into(),
        cwd: Some("/home/u/src".into()),
        policy: Policy::Detach,
        key: format!("{session:032x}"),
        started: 1_794_000_000,
        profile: Some("Agent".into()),
        owned: true,
        detached_secs: 30,
        agent: Some(client::AgentInfo {
            activity,
            name: Some("fake-acp-agent".into()),
            title: None,
            updated_at: None,
        }),
        ..Default::default()
    }
}

/// An `AGENT_FETCH`.
fn fetch(req: u64, session: u32, before: u64, max_bytes: u32) -> Step {
    c(client::ToCore::AgentFetch(client::AgentFetch {
        req,
        session,
        before,
        max_bytes,
        thread: None,
    }))
}

/// One `AGENT_PAGE` frame of `events`, the last when `last` is given.
fn page(req: u64, session: u32, events: Vec<serde_json::Value>, last: Option<bool>) -> Step {
    s(client::ToClient::AgentPage(client::AgentPage {
        req,
        session,
        thread: None,
        events: events.into_iter().map(sorted).collect(),
        last: last.map(|more| client::PageEnd { more }),
    }))
}

fn window(from: u64, earlier: u64) -> serde_json::Value {
    json!({"event": "window", "from": from, "earlier": earlier})
}

fn trimmed(through: u64, dropped: u64) -> serde_json::Value {
    json!({"event": "trimmed", "through": through, "dropped": dropped})
}

/// Transcripts added by `agents-log-paging`, within protocol 4 and H1 3
/// before they shipped (its design decision 2).
fn paging_transcripts() -> Vec<Transcript> {
    let attach = |req: u64, session: u32, page: Option<u32>| {
        c(client::ToCore::Attach(client::Attach {
            req,
            session,
            cols: 0,
            rows: 0,
            page,
        }))
    };
    let replay_start = |req: u64, session: u32| {
        s(client::ToClient::ReplayStart(client::ReplayStart {
            req: Some(req),
            session,
            pid: 5000 + session,
        }))
    };
    let replay_end = |session: u32| s(client::ToClient::ReplayEnd(client::SessionRef { session }));
    vec![
        Transcript {
            name: "client-agent-attach-paged",
            protocol: Protocol::Client4,
            about: "Protocol 4 with paging: attaching a long agent session with a smaller page asked for, its replay a page of the newest entries behind a trim and a window, then live events, one below the window (ignored by the client) and one above it.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                attach(2, 2, Some(16_384)),
                replay_start(2, 2),
                transcript(
                    2,
                    vec![
                        trimmed(40, 40),
                        window(118, 77),
                        added(118, text_entry("user", "and then the tests")),
                        added(
                            119,
                            json!({"type": "tool", "call": "call_9", "title": "Run cargo test", "kind": "execute", "status": "in_progress"}),
                        ),
                        added(120, text_entry("agent", "The tests are running.")),
                        json!({"event": "conversation", "conversation": {"id": CONVERSATION, "cwd": "/home/u/src", "continuation": "resume", "title": "Notes and tests"}}),
                        turn(json!({"turn": "working"})),
                        ready(),
                    ],
                ),
                replay_end(2),
                transcript(
                    2,
                    vec![
                        json!({"event": "tool_changed", "id": 60, "status": "completed"}),
                        json!({"event": "tool_changed", "id": 119, "status": "completed"}),
                        json!({"event": "appended", "id": 120, "text": " They pass."}),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-fetch",
            protocol: Protocol::Client4,
            about: "Protocol 4 with paging: an attach's page behind a window, a fetch answered in two frames with more to come, a trim that takes the window while a second fetch is out, and that fetch's empty page.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                attach(2, 3, None),
                replay_start(2, 3),
                transcript(
                    3,
                    vec![
                        window(5, 4),
                        added(5, text_entry("agent", "The fifth entry.")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                        ready(),
                    ],
                ),
                replay_end(3),
                fetch(3, 3, 5, 262_144),
                page(
                    3,
                    3,
                    vec![
                        added(3, text_entry("user", "Write notes.md")),
                        added(4, permission_entry(Some("call_1"), "Write notes.md")),
                        json!({"event": "answered", "id": 4, "outcome": {"outcome": "selected", "option": "allow-once"}}),
                    ],
                    None,
                ),
                page(3, 3, vec![], Some(true)),
                fetch(4, 3, 3, 262_144),
                transcript(3, vec![trimmed(2, 2)]),
                page(4, 3, vec![], Some(false)),
                prompt(5, 3, "and then the tests"),
                ok(5),
                transcript(
                    3,
                    vec![
                        added(6, text_entry("user", "and then the tests")),
                        turn(json!({"turn": "working"})),
                    ],
                ),
            ],
        },
        Transcript {
            name: "client-agent-fetch-refused",
            protocol: Protocol::Client4,
            about: "Protocol 4 with paging: fetches refused for a session the core doesn't have, a terminal session, an agent session attached to no one here, and one whose replay hasn't ended; and one from a protocol 3 client.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                fetch(2, 9, 5, 262_144),
                error(Some(2), Some(9), "no session 9"),
                fetch(3, 1, 5, 262_144),
                error(Some(3), Some(1), "session 1 isn't an agent session"),
                fetch(4, 2, 5, 262_144),
                error(Some(4), Some(2), "session 2 isn't attached to this client"),
                attach(5, 2, None),
                fetch(6, 2, 5, 262_144),
                error(Some(6), Some(2), "session 2's replay hasn't ended"),
                replay_start(5, 2),
                transcript(2, vec![window(5, 4), added(5, text_entry("agent", "hi")), ready()]),
                replay_end(2),
            ],
        },
        Transcript {
            name: "client-agent-fetch-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client sending AGENT_FETCH is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                fetch(2, 2, 5, 262_144),
                error(Some(2), Some(2), "AGENT_FETCH needs client protocol 4"),
            ],
        },
        Transcript {
            name: "holder-checkpoint-append",
            protocol: Protocol::Holder,
            about: "H1 version 3 with appended checkpoints: an agent session's whole checkpoint, two appends to it, the core leaving, and on the next core's connection the adoption, the stored checkpoint coming back as the three parts in one blob.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 1,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::None,
                        sessions: Vec::new(),
                    })),
                    ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                        session: 2,
                        command: "fake-acp-agent".into(),
                        args: vec!["--script".into(), "/home/u/turn.script".into()],
                        cwd: Some("/home/u/src".into()),
                        env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                        meta: meta("detach", AGENT),
                    })),
                    h(holder::ToCore::Spawned(holder::Spawned { session: 2, pid: 5002 })),
                ],
                // `covers` is an offset in the session's output
                // (`agents-checkpoint-partial-line`): 120, then 64 and 30
                // more.
                checkpoint_to_holder(2, APPEND_BASE, 16, 120),
                append_to_holder(2, APPEND_FIRST, 16, 184),
                append_to_holder(2, APPEND_SECOND, 16, 214),
                vec![
                    ch(holder::ToHolder::Goodbye(holder::Goodbye { handover: false })),
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::Crash,
                        sessions: vec![holder::HeldSession {
                            session: 2,
                            pid: 5002,
                            cols: 0,
                            rows: 0,
                            exit: None,
                            meta: meta("detach", AGENT),
                            truncated: false,
                            mode: holder::SpawnMode::Pipes,
                        }],
                    })),
                ],
                adopted(2, &[APPEND_BASE, APPEND_FIRST, APPEND_SECOND].concat(), b"{\"jsonrpc\"", 16),
            ]
            .concat(),
        },
        Transcript {
            name: "holder-checkpoint-append-refused",
            protocol: Protocol::Holder,
            about: "H1 with appended checkpoints refused: an append onto a session with no stored checkpoint, one announcing more than the 96 MiB limit, and on the next core's connection one from a core that negotiated version 2.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 1,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::None,
                        sessions: Vec::new(),
                    })),
                    ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                        session: 2,
                        command: "fake-acp-agent".into(),
                        args: Vec::new(),
                        cwd: None,
                        env: BTreeMap::new(),
                        meta: meta("detach", AGENT),
                    })),
                    h(holder::ToCore::Spawned(holder::Spawned { session: 2, pid: 5002 })),
                ],
                append_to_holder(2, APPEND_FIRST, 16, 64),
                vec![
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "the checkpoint append was refused: nothing to append to".into(),
                    })),
                    ch(holder::ToHolder::CheckpointAppend(holder::BlobBegin {
                        session: 2,
                        len: holder::MAX_CHECKPOINT_LEN + 1,
                    })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "session 2's blob is 100663297 bytes; the limit is 100663296".into(),
                    })),
                    ch(holder::ToHolder::Goodbye(holder::Goodbye { handover: false })),
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 2,
                        core_build: "d3f2".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 2,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::Crash,
                        sessions: Vec::new(),
                    })),
                    ch(holder::ToHolder::CheckpointAppend(holder::BlobBegin { session: 2, len: 5 })),
                    h(holder::ToCore::Error(holder::ErrorMessage {
                        session: Some(2),
                        message: "CHECKPOINT_APPEND needs H1 version 3".into(),
                    })),
                ],
            ]
            .concat(),
        },
    ]
}

/// A checkpoint's base and two appended segments, as the core's format 2
/// would write them (the holder reads none of it).
const APPEND_BASE: &[u8] = b"BACP\x00\x02B\x00\x00\x00\x00{\"log\":[]}";
const APPEND_FIRST: &[u8] = b"S\x00\x00\x00\x01{\"events\":[1]}";
const APPEND_SECOND: &[u8] = b"S\x00\x00\x00\x02{\"events\":[2]}";

fn append_to_holder(session: u32, bytes: &[u8], chunk_len: usize, covers: u64) -> Vec<Step> {
    let mut steps = checkpoint_to_holder(session, bytes, chunk_len, covers);
    let Step::CoreToHolder(holder::ToHolder::CheckpointBegin(begin)) = steps[0].clone() else {
        unreachable!("a checkpoint starts with its begin");
    };
    steps[0] = ch(holder::ToHolder::CheckpointAppend(begin));
    steps
}

fn agent_transcripts() -> Vec<Transcript> {
    let held_waiting = "and then the tests";
    vec![
        Transcript {
            name: "client-agent-session",
            protocol: Protocol::Client4,
            about: "Protocol 4: an agent session's spawn and its conversation, a turn with a waiting prompt discarded and queued again, a permission answered (and answered again, refused), a cancel holding the waiting prompt, its resend, a permission answered cancelled, the agent's exit and its restart continuing the conversation, a continuing spawn into a new session, and the closes.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/turn.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                    ]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                prompt(2, 1, "Write notes.md"),
                ok(2),
                transcript(
                    1,
                    vec![
                        added(1, text_entry("user", "Write notes.md")),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                transcript(1, vec![added(2, text_entry("agent", "I'll"))]),
                transcript(1, vec![json!({"event": "appended", "id": 2, "text": " write it.\n"})]),
                prompt(3, 1, held_waiting),
                ok(3),
                transcript(1, vec![queue(json!({"slot": "waiting", "text": held_waiting}))]),
                prompt(4, 1, "and lint"),
                error(Some(4), Some(1), "a prompt is already queued"),
                c(client::ToCore::AgentUnqueue(client::AgentRequest { req: 5, session: 1 })),
                ok(5),
                transcript(1, vec![queue(json!({"slot": "empty"}))]),
                prompt(6, 1, held_waiting),
                ok(6),
                transcript(1, vec![queue(json!({"slot": "waiting", "text": held_waiting}))]),
                transcript(
                    1,
                    vec![
                        added(
                            3,
                            json!({"type": "tool", "call": "call_1", "title": "Write notes.md", "kind": "edit", "status": "pending"}),
                        ),
                        added(4, permission_entry(Some("call_1"), "Write notes.md")),
                        turn(json!({"turn": "blocked"})),
                    ],
                ),
                answer(7, 1, 4, Some("allow-once")),
                ok(7),
                transcript(
                    1,
                    vec![
                        json!({"event": "answered", "id": 4, "outcome": {"outcome": "selected", "option": "allow-once"}}),
                        turn(json!({"turn": "working"})),
                        json!({"event": "tool_changed", "id": 3, "status": "completed"}),
                    ],
                ),
                answer(8, 1, 4, Some("reject-once")),
                error(Some(8), Some(1), "permission request 4 was already answered"),
                c(client::ToCore::AgentCancel(client::SessionRef { session: 1 })),
                transcript(
                    1,
                    vec![
                        queue(json!({"slot": "held", "text": held_waiting, "reason": {"hold": "cancelled"}})),
                        turn(json!({"turn": "cancelling"})),
                    ],
                ),
                transcript(1, vec![turn(json!({"turn": "ended", "stop": {"reason": "cancelled"}}))]),
                c(client::ToCore::AgentResend(client::AgentRequest { req: 9, session: 1 })),
                ok(9),
                transcript(
                    1,
                    vec![
                        queue(json!({"slot": "empty"})),
                        added(5, text_entry("user", held_waiting)),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                transcript(
                    1,
                    vec![
                        added(6, permission_entry(None, "Run cargo test")),
                        turn(json!({"turn": "blocked"})),
                    ],
                ),
                answer(10, 1, 6, None),
                ok(10),
                transcript(
                    1,
                    vec![
                        json!({"event": "answered", "id": 6, "outcome": {"outcome": "cancelled"}}),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                transcript(
                    1,
                    vec![
                        added(7, text_entry("agent", "I didn't run the tests.")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                    ],
                ),
                c(client::ToCore::AgentUnqueue(client::AgentRequest { req: 11, session: 1 })),
                error(Some(11), Some(1), "nothing is queued"),
                // The agent exits; its conversation can be continued, so the
                // session stays, and the client restarts it.
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "code": 1, "stderr": "fatal: out of memory\n"}})],
                ),
                c(client::ToCore::AgentRestart(client::AgentRestart {
                    req: 12,
                    session: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/again.script".into()],
                    env: BTreeMap::from([
                        ("HOME".into(), "/home/u".into()),
                        ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                    ]),
                    terminals: false,
                    suggestions: client::Suggestions::On,
                    alone: false,
                    billing: client::BillingSetting::Auto,
                    tools: false,
                })),
                ok(12),
                transcript(
                    1,
                    vec![
                        added(8, notice("the agent was started again to continue the conversation")),
                        json!({"event": "agent", "state": {"agent": "starting"}}),
                    ],
                ),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                // A client whose session the server lost continues the
                // conversation in a new one.
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 13,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/load.script".into()],
                    cwd: None,
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    conversation: Some(client::AgentConversation {
                        id: CONVERSATION.into(),
                        cwd: "/home/u/src".into(),
                        kept: Vec::new(),
                    }),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 13,
                    session: 2,
                    pid: 5001,
                    key: KEY_2.into(),
                })),
                transcript(
                    2,
                    vec![
                        added(1, notice("this continues an earlier conversation; what follows is the agent's replay of it")),
                        added(2, text_entry("user", "Write notes.md")),
                        added(3, text_entry("agent", "I'll write it.\n")),
                        conversation("resume_and_load"),
                        ready(),
                    ],
                ),
                c(client::ToCore::Close(client::SessionRef { session: 1 })),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "stderr": ""}})],
                ),
                exit(1, None),
                c(client::ToCore::Close(client::SessionRef { session: 2 })),
                transcript(
                    2,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "stderr": ""}})],
                ),
                exit(2, None),
            ],
        },
        // Added by `agents-login`, within protocol 4 before it shipped (its
        // design decision 2).
        Transcript {
            name: "client-agent-login",
            protocol: Protocol::Client4,
            about: "Protocol 4: an agent that needs a login at its start, offering two methods; a login refused for a method it doesn't offer, one accepted and cancelled, one accepted again and answered, and the session ready.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::SpawnAgent(client::SpawnAgent {
                    req: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/login.script".into()],
                    cwd: Some("~/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    policy: Policy::Detach,
                    profile: Some("Agent".into()),
                    ..Default::default()
                })),
                s(client::ToClient::Spawned(client::Spawned {
                    req: 1,
                    session: 1,
                    pid: 5000,
                    key: KEY.into(),
                })),
                transcript(1, vec![login_required("Authentication required")]),
                login(2, 1, "no-such-method"),
                error(
                    Some(2),
                    Some(1),
                    "session 1: the agent offers no login method \"no-such-method\"",
                ),
                login(3, 1, "oauth-personal"),
                ok(3),
                transcript(1, vec![logging_in()]),
                c(client::ToCore::AgentCancel(client::SessionRef { session: 1 })),
                transcript(1, vec![login_required("Authentication required")]),
                login(4, 1, "oauth-personal"),
                ok(4),
                transcript(1, vec![logging_in()]),
                transcript(1, vec![json!({"event": "agent", "state": {"agent": "starting"}})]),
                transcript(1, vec![conversation("resume_and_load"), ready()]),
                c(client::ToCore::Close(client::SessionRef { session: 1 })),
                transcript(
                    1,
                    vec![json!({"event": "agent", "state": {"agent": "exited", "stderr": ""}})],
                ),
                exit(1, None),
            ],
        },
        Transcript {
            name: "client-agent-attach",
            protocol: Protocol::Client4,
            about: "Protocol 4: listing agent sessions, attaching one blocked on a permission request (its replay, then live events), a refused resize, a layout, and the list after a detach.",
            steps: vec![
                hello_4(TOKEN),
                welcome_4(),
                c(client::ToCore::List(client::Request { req: 1 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 1,
                    sessions: vec![
                        client::SessionInfo {
                            session: 1,
                            pid: 5001,
                            command: "bash -l".into(),
                            cwd: Some("/home/u".into()),
                            policy: Policy::Detach,
                            cols: 80,
                            rows: 24,
                            key: KEY.into(),
                            ..Default::default()
                        },
                        client::SessionInfo {
                            layout: Some(sorted(json!({"v": 1, "zones": {"active": true, "key": format!("{:032x}", 2)}}))),
                            ..agent_info(2, client::AgentActivity::Blocked)
                        },
                        agent_info(3, client::AgentActivity::Idle),
                        agent_info(4, client::AgentActivity::Done),
                        agent_info(5, client::AgentActivity::Error),
                    ],
                })),
                c(client::ToCore::Attach(client::Attach {
                    req: 2,
                    session: 2,
                    cols: 0,
                    rows: 0,
                    page: None,
                })),
                s(client::ToClient::ReplayStart(client::ReplayStart {
                    req: Some(2),
                    session: 2,
                    pid: 5002,
                })),
                transcript(
                    2,
                    vec![
                        added(1, text_entry("user", "Write notes.md")),
                        added(2, text_entry("thought", "The user wants a file.")),
                        added(3, permission_entry(Some("call_1"), "Write notes.md")),
                        queue(json!({"slot": "waiting", "text": "and then the tests"})),
                        turn(json!({"turn": "blocked"})),
                        ready(),
                    ],
                ),
                s(client::ToClient::ReplayEnd(client::SessionRef { session: 2 })),
                answer(3, 2, 3, Some("reject-once")),
                ok(3),
                transcript(
                    2,
                    vec![
                        json!({"event": "answered", "id": 3, "outcome": {"outcome": "selected", "option": "reject-once"}}),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                c(client::ToCore::Resize(client::Resize {
                    session: 2,
                    cols: 80,
                    rows: 24,
                    cell_w: 9,
                    cell_h: 18,
                })),
                error(None, Some(2), "session 2 is an agent session, which has no size"),
                transcript(
                    2,
                    vec![
                        added(4, text_entry("agent", "I won't write it, then.")),
                        turn(json!({"turn": "ended", "stop": {"reason": "end_turn"}})),
                        queue(json!({"slot": "empty"})),
                        added(5, text_entry("user", "and then the tests")),
                        turn(json!({"turn": "working"})),
                    ],
                ),
                c(client::ToCore::SetLayout(client::SetLayout {
                    session: 2,
                    layout: Some(sorted(json!({"v": 1, "zones": {"key": format!("{:032x}", 2)}}))),
                })),
                c(client::ToCore::Detach(client::Detach {
                    session: 2,
                    layout: Some(sorted(json!({"v": 1, "zones": {"active": true, "key": format!("{:032x}", 2)}}))),
                })),
                c(client::ToCore::List(client::Request { req: 4 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 4,
                    sessions: vec![client::SessionInfo {
                        owned: false,
                        detached_secs: 0,
                        layout: Some(sorted(json!({"v": 1, "zones": {"active": true, "key": format!("{:032x}", 2)}}))),
                        ..agent_info(2, client::AgentActivity::Working)
                    }],
                })),
            ],
        },
        Transcript {
            name: "client-agent-old-client",
            protocol: Protocol::Client3,
            about: "A protocol 3 client of a core with agent sessions: the list leaves them out, and attaching one by its id is refused.",
            steps: vec![
                c(client::ToCore::Hello(client::Hello {
                    min: 1,
                    max: 3,
                    client_version: "0.5.0".into(),
                    client_token: TOKEN.into(),
                    ..Default::default()
                })),
                s(client::ToClient::Welcome(client::Welcome {
                    protocol: 3,
                    core_version: "0.6.0".into(),
                    core_build: "e4a3".into(),
                    pid: 4242,
                    holder_protocols: vec![3],
                    find_files: false,
                    find_dirs: false,
                    clear: false,
                    usage: false,
                    manage: false,
                    background: false,
                    quota: false,
                    git: false,
                    home: None,
                    send_now: false,
                    paced: false,
                    small_pictures: false,
                    remote: false,
                    rules: false,
                })),
                c(client::ToCore::List(client::Request { req: 1 })),
                s(client::ToClient::Sessions(client::Sessions {
                    req: 1,
                    sessions: vec![client::SessionInfo {
                        session: 1,
                        pid: 5001,
                        command: "bash -l".into(),
                        cwd: Some("/home/u".into()),
                        policy: Policy::Detach,
                        cols: 80,
                        rows: 24,
                        key: KEY.into(),
                        ..Default::default()
                    }],
                })),
                c(client::ToCore::Attach(client::Attach {
                    req: 2,
                    session: 2,
                    cols: 80,
                    rows: 24,
                    page: None,
                })),
                error(
                    Some(2),
                    Some(2),
                    "session 2 is an agent session, which needs client protocol 4",
                ),
            ],
        },
        Transcript {
            name: "holder-spawn-pipes",
            protocol: Protocol::Holder,
            about: "H1 version 3: a program on plain pipes, its JSON lines both ways, a refused resize, a failed spawn, and its stderr tail before its exit.",
            steps: vec![
                ch(holder::ToHolder::Hello(holder::Hello {
                    min: 1,
                    max: 3,
                    core_build: "e4a3".into(),
                    instance: 1,
                })),
                h(holder::ToCore::Welcome(holder::Welcome {
                    protocol: 3,
                    build: "e4a3".into(),
                    pid: 4243,
                    previous: Previous::None,
                    sessions: Vec::new(),
                })),
                ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                    session: 1,
                    command: "fake-acp-agent".into(),
                    args: vec!["--script".into(), "/home/u/turn.script".into()],
                    cwd: Some("/home/u/src".into()),
                    env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                    meta: meta("detach", AGENT),
                })),
                h(holder::ToCore::Spawned(holder::Spawned {
                    session: 1,
                    pid: 5000,
                })),
                ch(holder::ToHolder::Input(holder::Data {
                    session: 1,
                    bytes: br#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}}"#
                        .iter()
                        .copied()
                        .chain(*b"\n")
                        .collect(),
                })),
                h(holder::ToCore::Output(holder::Data {
                    session: 1,
                    bytes: b"{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1,\"text\":\"tab\\t\\r\\n\xc3\xa9\"}}\n".to_vec(),
                })),
                ch(holder::ToHolder::Resize(holder::Resize {
                    session: 1,
                    cols: 80,
                    rows: 24,
                    cell_w: 9,
                    cell_h: 18,
                })),
                h(holder::ToCore::Error(holder::ErrorMessage {
                    session: Some(1),
                    message: "session 1 is on pipes and has no size".into(),
                })),
                ch(holder::ToHolder::SpawnPipes(holder::SpawnPipes {
                    session: 2,
                    command: "/nonexistent".into(),
                    args: Vec::new(),
                    cwd: None,
                    env: BTreeMap::new(),
                    meta: meta("kill", "/nonexistent"),
                })),
                h(holder::ToCore::SpawnFailed(holder::SpawnFailed {
                    session: 2,
                    message: "cannot run /nonexistent: No such file or directory (os error 2)"
                        .into(),
                })),
                ch(holder::ToHolder::Hangup(holder::SessionRef { session: 1 })),
                h(holder::ToCore::StderrTail(holder::Data {
                    session: 1,
                    bytes: b"stdin closed; exiting\n".to_vec(),
                })),
                h(holder::ToCore::Exited(holder::Exited {
                    session: 1,
                    code: Some(0),
                })),
            ],
        },
        Transcript {
            name: "holder-pipes-adopt",
            protocol: Protocol::Holder,
            about: "H1 version 3: a core adopts a holder with a terminal session and two pipe sessions, one running and one that exited with no core, whose stderr tail follows its tail.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 3,
                        core_build: "e4a3".into(),
                        instance: 2,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 3,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::Crash,
                        sessions: vec![
                            holder::HeldSession {
                                session: 1,
                                pid: 5001,
                                cols: 80,
                                rows: 24,
                                exit: None,
                                meta: meta("detach", "bash -l"),
                                truncated: false,
                                mode: holder::SpawnMode::Pty,
                            },
                            holder::HeldSession {
                                session: 2,
                                pid: 5002,
                                cols: 0,
                                rows: 0,
                                exit: None,
                                meta: meta("detach", AGENT),
                                truncated: false,
                                mode: holder::SpawnMode::Pipes,
                            },
                            holder::HeldSession {
                                session: 3,
                                pid: 5003,
                                cols: 0,
                                rows: 0,
                                exit: Some(holder::ExitStatus { code: Some(1) }),
                                meta: meta("kill", AGENT),
                                truncated: false,
                                mode: holder::SpawnMode::Pipes,
                            },
                        ],
                    })),
                ],
                adopted(1, CHECKPOINT, b"ls\r\n", 16),
                adopted(
                    2,
                    b"agent-checkpoint 1\n{\"transcript\":[]}",
                    b"{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{}}\n{\"jsonrpc\"",
                    16,
                ),
                adopted(3, b"agent-checkpoint 1\n{}", b"", 16),
                vec![
                    h(holder::ToCore::StderrTail(holder::Data {
                        session: 3,
                        bytes: b"fatal: no model\n".to_vec(),
                    })),
                    ch(holder::ToHolder::Input(holder::Data {
                        session: 2,
                        bytes: b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session/cancel\"}\n".to_vec(),
                    })),
                ],
            ]
            .concat(),
        },
        Transcript {
            name: "holder-pipes-old-core",
            protocol: Protocol::Holder,
            about: "An H1 version 2 core adopting a version 3 holder with a pipe session: WELCOME lists only the terminal session, and only its output is sent.",
            steps: [
                vec![
                    ch(holder::ToHolder::Hello(holder::Hello {
                        min: 1,
                        max: 2,
                        core_build: "d3f2".into(),
                        instance: 3,
                    })),
                    h(holder::ToCore::Welcome(holder::Welcome {
                        protocol: 2,
                        build: "e4a3".into(),
                        pid: 4243,
                        previous: Previous::Handover,
                        sessions: vec![holder::HeldSession {
                            session: 1,
                            pid: 5001,
                            cols: 80,
                            rows: 24,
                            exit: None,
                            meta: meta("detach", "bash -l"),
                            truncated: false,
                            mode: holder::SpawnMode::Pty,
                        }],
                    })),
                ],
                adopted(1, CHECKPOINT, b"", 16),
                vec![h(holder::ToCore::Output(holder::Data {
                    session: 1,
                    bytes: b"$ ".to_vec(),
                }))],
            ]
            .concat(),
        },
    ]
}
