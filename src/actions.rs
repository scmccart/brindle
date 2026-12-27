//! Actions and default keybindings.

use gpui::{Action, App, FocusHandle, KeyBinding, NoAction, SharedString, Window, actions};

use crate::config::ConfigFinding;
use crate::ids::TabTarget;
use crate::settings::Settings;

actions!(
    brindle,
    [
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        MoveTabLeft,
        MoveTabRight,
        RenameTab,
        CloseWindow,
        Copy,
        Paste,
        PastePrimary,
        SelectAll,
        CopyLink,
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        ScrollLineUp,
        ScrollLineDown,
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom,
        ClearScrollback,
        JumpToPreviousPrompt,
        JumpToNextPrompt,
        SelectLastOutput,
        CopyLastOutput,
        CopyLastCommand,
        /// Attaches the last command's output to an agent zone's next
        /// prompt (OpenSpec change `agents-prompt-context`), asking which
        /// zone when the window has several.
        SendLastOutputToAgent,
        Find,
        FindNext,
        FindPrevious,
        FindClose,
        FindToggleCase,
        FindToggleRegex,
        OpenProfilePicker,
        OpenCommandPalette,
        ReloadConfig,
        OpenConfig,
        OpenSettings,
        /// Opens or closes the active tab's sidebar (OpenSpec change
        /// `ui-sidebar`, decision 4): the settings tab's list of sections,
        /// or its sheet in a narrow window. Available while the active tab
        /// has a sidebar.
        ToggleSidebar,
        /// Dismisses the window's transient notices on its config line (a
        /// link Brindle didn't open), leaving the config's errors and
        /// findings. Available while one shows.
        DismissNotices,
        /// Asks for the secret store's unlock (OpenSpec change
        /// `env-secrets`): the window warning's Unlock. Available while
        /// secrets are locked and no prompt shows.
        UnlockSecrets,
        /// Relocks secrets as a workstation lock does (OpenSpec change
        /// `env-secrets`): a debug hook for `--action`, which acts only on
        /// the `BRINDLE_TEST_SECRET_STORE` stand-in. Hidden (no label, no
        /// default key).
        SimulateWorkstationLock,
        /// Splits the active zone with a terminal zone to its right
        /// (OpenSpec change `zones-mixed-tabs`, decision 4); its profile as
        /// `zone_view::split_choice` gives it. `split_zone_right` is its
        /// old name.
        SplitTerminalRight,
        /// The same, below.
        SplitTerminalDown,
        /// Splits the active zone with an agent zone to its right.
        SplitAgentRight,
        /// The same, below.
        SplitAgentDown,
        /// Splits the active zone with a profile chosen from a palette of
        /// every profile, to its right. No default key.
        SplitRightWithProfile,
        /// The same, below.
        SplitDownWithProfile,
        CloseZone,
        FocusZoneLeft,
        FocusZoneRight,
        FocusZoneUp,
        FocusZoneDown,
        Quit,
        AttachSession,
        /// Puts keyboard focus on the tab strip, a tab list: arrows, home and
        /// end then switch tabs, and enter or escape return focus to the
        /// terminal. Hidden (no label, no default key).
        FocusTabStrip,
        /// Opens the profile menu below the strip's `⌄` button (closes it
        /// when it reaches an open one, as from `--action`). Hidden (no
        /// label, no default key).
        OpenProfileMenu,
        /// Opens the active tab's menu (what a right-click on its face opens)
        /// below the tab. Hidden (no label, no default key).
        OpenTabMenu,
        /// Opens the active zone's menu (what a right-click on its header
        /// opens) below the header. Hidden (no label, no default key).
        OpenZoneMenu,
        // The sessions palette: end the highlighted session. (The palettes'
        // other keys are the command list's and the overlay's.)
        PickerKill,
        // The directory palette: complete the highlighted row into the filter
        // (tab; other palettes keep tab inside).
        PickerComplete,
        // Settings dialog.
        SettingsUp,
        SettingsDown,
        SettingsFirst,
        SettingsLast,
        SettingsConfirm,
        SettingsNew,
        SettingsEdit,
        SettingsDelete,
        SettingsSectionNext,
        SettingsSectionPrev,
        SettingsSectionFirst,
        SettingsSectionLast,
        SettingsDuplicate,
        SettingsMoveUp,
        SettingsMoveDown,
        // An agent zone's (`AgentView`), available only while one has
        // focus.
        /// Sends the prompt input's text, as enter does.
        AgentSubmit,
        /// Stops the agent's running turn, as escape does.
        AgentCancel,
        /// Removes the queued prompt, or discards a held one.
        AgentUnqueue,
        /// Gives the queued prompt to the agent now: into the turn it runs,
        /// or after the turn is stopped.
        AgentSendNow,
        /// Sends the held prompt again.
        AgentResend,
        /// Continues the conversation of an agent that exited or was lost,
        /// as the Continue conversation button does.
        AgentContinue,
        /// Shows the next step of the focused question card, with no check
        /// and wrapping (OpenSpec change `agents-question-steps`, decision
        /// 4); bound in `AgentQuestion` only.
        QuestionNextStep,
        /// Shows the previous step of the focused question card, as
        /// `QuestionNextStep` shows the next.
        QuestionPrevStep,
        /// Lists the earlier conversations of the agent zone's profile in
        /// its directory, as its Conversations… button does (OpenSpec
        /// change `agents-session-list`).
        AgentConversations,
        /// Lists the agent session's options, leading to their choices
        /// (OpenSpec change `agents-commands`).
        AgentOptions,
        /// Lists the user messages the conversation can be rewound to,
        /// each opening the rewind confirmation (OpenSpec change
        /// `agents-air-session-management`).
        AgentRewind,
        /// Lists the whole conversation and the user messages it can be
        /// forked before, each forking at once.
        AgentFork,
        /// Sets the session's mode to the choice after the current one,
        /// wrapping.
        AgentNextMode,
        /// Forgets the option values the active agent zone's profile
        /// remembers, so its new conversations start with the profile's
        /// `options` again (OpenSpec change `agents-option-memory`,
        /// decision 6).
        AgentForgetOptions,
        /// Shows the main conversation in place of a subagent's (OpenSpec
        /// change `agents-air-background-work`, decision 13).
        AgentBackToMain,
        /// Shows the next subagent in the order they started, the first
        /// from the main conversation; stays put at the last.
        AgentNextSubagent,
        /// Shows the previous subagent, the newest from the main
        /// conversation; stays put at the first.
        AgentPreviousSubagent,
        /// Lists the background tasks the agent can stop, each stopping
        /// its task (decision 10). Nothing stops all background work.
        AgentStopTask,
        /// Lists the files the agent sent in the conversation shown, each
        /// shown in its folder when chosen (OpenSpec change
        /// `agents-mcp-server`, decision 14): a row is no focus stop, so
        /// this is the keyboard's way to one.
        AgentShowSentFile,
        AgentOpenSentImage,
        /// Pauses, resumes or clears the agent's goal (decision 12).
        AgentPauseGoal,
        AgentResumeGoal,
        AgentClearGoal,
        /// Turns the agent's Remote Control on or off, as the `Remote`
        /// button's menu does (OpenSpec change `agents-remote-control`).
        AgentRemoteControlOn,
        AgentRemoteControlOff,
        /// Copies the link that opens the session in Claude's own clients.
        CopyRemoteControlLink,
        /// Pauses the user's permission rules in the agent's session, or has
        /// them decide again, as the `Rules` button's menu does (OpenSpec
        /// change `agents-permission-rules`).
        AgentPauseRules,
        AgentResumeRules,
        /// Lists an agent profile's earlier conversations in the pane's
        /// directory, asking which profile when the config has several.
        AgentContinueConversation,
        /// Asks for a path on the agent's host and attaches it to the next
        /// prompt as a link (OpenSpec change `agents-prompt-context`).
        AgentAttachFile,
        /// Removes every attachment of the next prompt.
        AgentClearAttachments,
        /// Attaches the clipboard's image to the next prompt, whatever
        /// else it holds (OpenSpec change `agents-prompt-images`).
        AgentPasteImage,
        /// Copies the queued prompt's text, waiting or held.
        CopyQueuedPrompt,
        /// Copies the agent's latest message.
        CopyLastAgentMessage,
        /// Copies the last code block of the agent's latest message that
        /// has one.
        CopyLastCodeBlock,
        /// Copies the last table of the agent's latest message that has
        /// one as Markdown (OpenSpec change `agents-table-copy`).
        CopyLastTableMarkdown,
        /// The same, as plain HTML.
        CopyLastTableHtml,
        /// Opens every thought when one is closed, else closes them all.
        ToggleAgentThoughts,
        /// Opens every step group when one is closed, else closes them all
        /// (OpenSpec change `agents-tool-steps`).
        ToggleAgentSteps,
        /// Opens the newest tool call with a detail in the zone's sheet, or,
        /// with one open, the call before it (OpenSpec change
        /// `agents-ui-reference-gaps`, decision 5).
        AgentPreviousToolCall,
        /// With a tool call's sheet open, shows the call after it.
        AgentNextToolCall,
        /// Draws every notice the `[agent] transcript` setting hides in this
        /// agent zone, or hides them again (OpenSpec change
        /// `agents-transcript-verbosity`).
        ToggleDetailNotices,
        /// Opens the agent's plan, or closes it (OpenSpec change
        /// `agents-plans`).
        ToggleAgentPlan,
        /// Asks the server to put away every plan the zone shows.
        AgentDismissPlan,
        /// Scrolls the conversation to its end, which it then follows.
        AgentScrollToBottom,
    ]
);

/// Activate a tab: the nth from the left (from 0), or the last.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = brindle, no_json)]
pub struct ActivateTab(pub TabTarget);

/// Open a new tab using the profile at a 0-based index.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = brindle, no_json)]
pub struct NewTabWithProfile(pub usize);

/// Builds the action of a table entry.
type ActionBuilder = fn() -> Box<dyn Action>;

/// Builds the action of a numbered entry from its 1-based number.
type NumberedBuilder = fn(usize) -> Box<dyn Action>;

/// Every bindable action without a parameter: config name, command palette
/// label (`None` keeps it out of the palette) and constructor.
const ACTIONS: &[(&str, Option<&str>, ActionBuilder)] = &[
    ("new_tab", Some("New Tab"), || Box::new(NewTab)),
    ("close_tab", Some("Close Tab"), || Box::new(CloseTab)),
    ("next_tab", Some("Next Tab"), || Box::new(NextTab)),
    ("prev_tab", Some("Previous Tab"), || Box::new(PrevTab)),
    ("last_tab", Some("Go to Last Tab"), || Box::new(ActivateTab(TabTarget::Last))),
    ("move_tab_left", Some("Move Tab Left"), || Box::new(MoveTabLeft)),
    ("move_tab_right", Some("Move Tab Right"), || Box::new(MoveTabRight)),
    ("rename_tab", Some("Rename Tab"), || Box::new(RenameTab)),
    ("close_window", Some("Close Window"), || Box::new(CloseWindow)),
    ("copy", Some("Copy"), || Box::new(Copy)),
    ("paste", Some("Paste"), || Box::new(Paste)),
    ("paste_primary", Some("Paste Primary Selection"), || Box::new(PastePrimary)),
    ("select_all", Some("Select All"), || Box::new(SelectAll)),
    ("copy_link", Some("Copy Link Under Mouse"), || Box::new(CopyLink)),
    ("increase_font_size", Some("Increase Font Size"), || Box::new(IncreaseFontSize)),
    ("decrease_font_size", Some("Decrease Font Size"), || Box::new(DecreaseFontSize)),
    ("reset_font_size", Some("Reset Font Size"), || Box::new(ResetFontSize)),
    ("scroll_line_up", Some("Scroll Line Up"), || Box::new(ScrollLineUp)),
    ("scroll_line_down", Some("Scroll Line Down"), || Box::new(ScrollLineDown)),
    ("scroll_page_up", Some("Scroll Page Up"), || Box::new(ScrollPageUp)),
    ("scroll_page_down", Some("Scroll Page Down"), || Box::new(ScrollPageDown)),
    ("scroll_to_top", Some("Scroll to Top"), || Box::new(ScrollToTop)),
    ("scroll_to_bottom", Some("Scroll to Bottom"), || Box::new(ScrollToBottom)),
    ("clear_scrollback", Some("Clear Scrollback"), || Box::new(ClearScrollback)),
    ("jump_to_previous_prompt", Some("Jump to Previous Prompt"), || Box::new(JumpToPreviousPrompt)),
    ("jump_to_next_prompt", Some("Jump to Next Prompt"), || Box::new(JumpToNextPrompt)),
    ("select_last_output", Some("Select Last Command Output"), || Box::new(SelectLastOutput)),
    ("copy_last_output", Some("Copy Last Command Output"), || Box::new(CopyLastOutput)),
    ("copy_last_command", Some("Copy Last Command Line"), || Box::new(CopyLastCommand)),
    ("send_last_output_to_agent", Some("Send Last Command Output to Agent"), || Box::new(SendLastOutputToAgent)),
    ("find", Some("Find"), || Box::new(Find)),
    // The find bar's own actions act on an open bar, so they stay out of
    // the palette.
    ("find_next", None, || Box::new(FindNext)),
    ("find_previous", None, || Box::new(FindPrevious)),
    ("find_close", None, || Box::new(FindClose)),
    ("find_toggle_case", None, || Box::new(FindToggleCase)),
    ("find_toggle_regex", None, || Box::new(FindToggleRegex)),
    ("open_profile_picker", Some("New Tab from Profile"), || Box::new(OpenProfilePicker)),
    ("open_command_palette", None, || Box::new(OpenCommandPalette)),
    ("reload_config", Some("Reload Config"), || Box::new(ReloadConfig)),
    ("open_config", Some("Open Config"), || Box::new(OpenConfig)),
    ("open_settings", Some("Open Settings"), || Box::new(OpenSettings)),
    ("toggle_sidebar", Some("Toggle Sidebar"), || Box::new(ToggleSidebar)),
    ("dismiss_notices", Some("Dismiss Notices"), || Box::new(DismissNotices)),
    // Listed only while secrets are locked and no prompt shows.
    ("unlock_secrets", Some("Unlock Secrets"), || Box::new(UnlockSecrets)),
    // A debug hook for `--action`: it acts on the test stand-in alone.
    ("simulate_workstation_lock", None, || Box::new(SimulateWorkstationLock)),
    ("split_terminal_right", Some("Split Terminal Right"), || Box::new(SplitTerminalRight)),
    ("split_terminal_down", Some("Split Terminal Down"), || Box::new(SplitTerminalDown)),
    ("split_agent_right", Some("Split Agent Right"), || Box::new(SplitAgentRight)),
    ("split_agent_down", Some("Split Agent Down"), || Box::new(SplitAgentDown)),
    ("split_right_with_profile", Some("Split Right With Profile…"), || Box::new(SplitRightWithProfile)),
    ("split_down_with_profile", Some("Split Down With Profile…"), || Box::new(SplitDownWithProfile)),
    ("close_zone", Some("Close Zone"), || Box::new(CloseZone)),
    ("focus_zone_left", Some("Focus Zone Left"), || Box::new(FocusZoneLeft)),
    ("focus_zone_right", Some("Focus Zone Right"), || Box::new(FocusZoneRight)),
    ("focus_zone_up", Some("Focus Zone Up"), || Box::new(FocusZoneUp)),
    ("focus_zone_down", Some("Focus Zone Down"), || Box::new(FocusZoneDown)),
    ("attach_session", Some("Attach Session…"), || Box::new(AttachSession)),
    // The workspace's: any pane, while the config has an agent profile.
    ("agent_continue_conversation", Some("Continue Agent Conversation…"), || Box::new(AgentContinueConversation)),
    ("quit", Some("Quit"), || Box::new(Quit)),
    // An agent zone's: the palette lists them only while one has focus.
    ("agent_submit", Some("Send Prompt"), || Box::new(AgentSubmit)),
    ("agent_cancel", Some("Stop Agent Turn"), || Box::new(AgentCancel)),
    ("agent_unqueue", Some("Remove Queued Prompt"), || Box::new(AgentUnqueue)),
    ("agent_send_now", Some("Send Queued Prompt Now"), || Box::new(AgentSendNow)),
    ("agent_resend", Some("Send Held Prompt Again"), || Box::new(AgentResend)),
    // Restarts a stopped agent on its conversation; listed only then
    // (`PaletteFacts::agent_continue`), as its old name, "Continue This
    // Conversation", said nothing of the restart (OpenSpec change
    // `agents-resume-asks-directory`, decision 6).
    ("agent_continue", Some("Restart Agent and Continue"), || Box::new(AgentContinue)),
    ("agent_conversations", Some("Agent Conversations…"), || Box::new(AgentConversations)),
    ("agent_options", Some("Agent Options…"), || Box::new(AgentOptions)),
    ("agent_rewind", Some("Rewind Agent Conversation…"), || Box::new(AgentRewind)),
    ("agent_fork", Some("Fork Agent Conversation…"), || Box::new(AgentFork)),
    ("agent_next_mode", Some("Next Agent Mode"), || Box::new(AgentNextMode)),
    ("agent_forget_options", Some("Forget Remembered Options"), || Box::new(AgentForgetOptions)),
    ("agent_back_to_main", Some("Back to Main Conversation"), || Box::new(AgentBackToMain)),
    ("agent_next_subagent", Some("Next Subagent"), || Box::new(AgentNextSubagent)),
    ("agent_previous_subagent", Some("Previous Subagent"), || Box::new(AgentPreviousSubagent)),
    ("agent_stop_task", Some("Stop Background Task…"), || Box::new(AgentStopTask)),
    ("agent_pause_goal", Some("Pause Agent Goal"), || Box::new(AgentPauseGoal)),
    ("agent_resume_goal", Some("Resume Agent Goal"), || Box::new(AgentResumeGoal)),
    ("agent_clear_goal", Some("Clear Agent Goal"), || Box::new(AgentClearGoal)),
    ("agent_remote_control_on", Some("Turn Agent Remote Control On"), || Box::new(AgentRemoteControlOn)),
    ("agent_remote_control_off", Some("Turn Agent Remote Control Off"), || Box::new(AgentRemoteControlOff)),
    ("copy_remote_control_link", Some("Copy Remote Control Link"), || Box::new(CopyRemoteControlLink)),
    ("agent_pause_rules", Some("Pause Permission Rules"), || Box::new(AgentPauseRules)),
    ("agent_resume_rules", Some("Resume Permission Rules"), || Box::new(AgentResumeRules)),
    ("agent_attach_file", Some("Attach File…"), || Box::new(AgentAttachFile)),
    ("agent_clear_attachments", Some("Clear Attachments"), || Box::new(AgentClearAttachments)),
    ("agent_paste_image", Some("Paste Image"), || Box::new(AgentPasteImage)),
    ("copy_queued_prompt", Some("Copy Queued Prompt"), || Box::new(CopyQueuedPrompt)),
    ("copy_last_agent_message", Some("Copy Last Agent Message"), || Box::new(CopyLastAgentMessage)),
    ("copy_last_code_block", Some("Copy Last Code Block"), || Box::new(CopyLastCodeBlock)),
    ("copy_last_table_markdown", Some("Copy Last Table as Markdown"), || Box::new(CopyLastTableMarkdown)),
    ("copy_last_table_html", Some("Copy Last Table as HTML"), || Box::new(CopyLastTableHtml)),
    ("toggle_agent_thoughts", Some("Toggle Agent Thoughts"), || Box::new(ToggleAgentThoughts)),
    ("toggle_agent_steps", Some("Toggle Agent Steps"), || Box::new(ToggleAgentSteps)),
    ("agent_previous_tool_call", Some("Previous Tool Call"), || Box::new(AgentPreviousToolCall)),
    ("agent_next_tool_call", Some("Next Tool Call"), || Box::new(AgentNextToolCall)),
    ("agent_show_sent_file", Some("Show Sent File in Folder…"), || Box::new(AgentShowSentFile)),
    ("agent_open_sent_image", Some("Open Sent Image"), || Box::new(AgentOpenSentImage)),
    ("toggle_detail_notices", Some("Toggle Detail Notices"), || Box::new(ToggleDetailNotices)),
    ("toggle_agent_plan", Some("Toggle Agent Plan"), || Box::new(ToggleAgentPlan)),
    ("agent_dismiss_plan", Some("Dismiss Agent Plan"), || Box::new(AgentDismissPlan)),
    ("agent_scroll_to_bottom", Some("Scroll Agent to Bottom"), || Box::new(AgentScrollToBottom)),
    // The tab strip as a keyboard stop: unlabelled, for `--action` and user
    // bindings (its keys are the tab list's own).
    ("focus_tab_strip", None, || Box::new(FocusTabStrip)),
    // The `⌄` button's profile menu: unlabelled (the palette has "New Tab
    // from Profile"), for `--action` and user bindings.
    ("open_profile_menu", None, || Box::new(OpenProfileMenu)),
    // The tab and zone header menus (a right-click opens them): unlabelled,
    // for `--action` and user bindings (GPUI has no menu key).
    ("open_tab_menu", None, || Box::new(OpenTabMenu)),
    ("open_zone_menu", None, || Box::new(OpenZoneMenu)),
    // The settings dialog's own actions: unlabelled, so they stay out of the
    // command palette, but `--action` and user bindings can reach them.
    ("settings_up", None, || Box::new(SettingsUp)),
    ("settings_down", None, || Box::new(SettingsDown)),
    ("settings_first", None, || Box::new(SettingsFirst)),
    ("settings_last", None, || Box::new(SettingsLast)),
    ("settings_confirm", None, || Box::new(SettingsConfirm)),
    // Escape and Tab in the dialog are the overlay's: a dismiss request
    // (the dialog answers it as cancel) and its focus scope's stops.
    ("settings_cancel", None, || Box::new(brindle_ui::Dismiss)),
    ("settings_next_field", None, || Box::new(brindle_ui::FocusNext)),
    ("settings_prev_field", None, || Box::new(brindle_ui::FocusPrev)),
    ("settings_new", None, || Box::new(SettingsNew)),
    ("settings_edit", None, || Box::new(SettingsEdit)),
    ("settings_delete", None, || Box::new(SettingsDelete)),
    // A question card's steps: no palette entry, as the settings dialog's.
    ("question_next_step", None, || Box::new(QuestionNextStep)),
    ("question_prev_step", None, || Box::new(QuestionPrevStep)),
    ("settings_section_next", None, || Box::new(SettingsSectionNext)),
    ("settings_section_prev", None, || Box::new(SettingsSectionPrev)),
    ("settings_section_first", None, || Box::new(SettingsSectionFirst)),
    ("settings_section_last", None, || Box::new(SettingsSectionLast)),
    ("settings_duplicate", None, || Box::new(SettingsDuplicate)),
    ("settings_move_up", None, || Box::new(SettingsMoveUp)),
    ("settings_move_down", None, || Box::new(SettingsMoveDown)),
    // A list's keys (a select's trigger and menu, the command list), for
    // `--action`: a choice field changes only through its menu.
    ("list_up", None, || Box::new(brindle_ui::ListUp)),
    ("list_down", None, || Box::new(brindle_ui::ListDown)),
    ("list_first", None, || Box::new(brindle_ui::ListFirst)),
    ("list_last", None, || Box::new(brindle_ui::ListLast)),
    ("list_confirm", None, || Box::new(brindle_ui::ListConfirm)),
    // Palette navigation and text editing, for `--action` and user bindings.
    // A palette's keys are its command list's and its overlay's, so these
    // names stand for the shared actions (enter in a prompt is
    // `ListConfirm` too); `picker_kill` is the sessions palette's own.
    ("picker_up", None, || Box::new(brindle_ui::ListUp)),
    ("picker_down", None, || Box::new(brindle_ui::ListDown)),
    ("picker_confirm", None, || Box::new(brindle_ui::ListConfirm)),
    ("picker_cancel", None, || Box::new(brindle_ui::Dismiss)),
    ("picker_kill", None, || Box::new(PickerKill)),
    ("picker_complete", None, || Box::new(PickerComplete)),
    ("text_input_left", None, || Box::new(brindle_ui::TextInputLeft)),
    ("text_input_right", None, || Box::new(brindle_ui::TextInputRight)),
    ("text_input_word_left", None, || Box::new(brindle_ui::TextInputWordLeft)),
    ("text_input_word_right", None, || Box::new(brindle_ui::TextInputWordRight)),
    ("text_input_home", None, || Box::new(brindle_ui::TextInputHome)),
    ("text_input_end", None, || Box::new(brindle_ui::TextInputEnd)),
    ("text_input_select_left", None, || Box::new(brindle_ui::TextInputSelectLeft)),
    ("text_input_select_right", None, || Box::new(brindle_ui::TextInputSelectRight)),
    ("text_input_select_word_left", None, || Box::new(brindle_ui::TextInputSelectWordLeft)),
    ("text_input_select_word_right", None, || Box::new(brindle_ui::TextInputSelectWordRight)),
    ("text_input_select_home", None, || Box::new(brindle_ui::TextInputSelectHome)),
    ("text_input_select_all", None, || Box::new(brindle_ui::TextInputSelectAll)),
    ("text_input_select_end", None, || Box::new(brindle_ui::TextInputSelectEnd)),
    ("text_input_backspace", None, || Box::new(brindle_ui::TextInputBackspace)),
    ("text_input_delete", None, || Box::new(brindle_ui::TextInputDelete)),
    ("text_input_delete_word_back", None, || Box::new(brindle_ui::TextInputDeleteWordBack)),
    ("text_input_copy", None, || Box::new(brindle_ui::TextInputCopy)),
    ("text_input_cut", None, || Box::new(brindle_ui::TextInputCut)),
    ("text_input_paste", None, || Box::new(brindle_ui::TextInputPaste)),
    ("none", None, || Box::new(NoAction)),
];

/// Actions taking a 1-based number, written as `<prefix><N>`.
const NUMBERED_ACTIONS: &[(&str, NumberedBuilder)] = &[
    ("activate_tab_", |n| Box::new(ActivateTab(TabTarget::Nth(n)))),
    ("new_tab_with_profile_", |n| Box::new(NewTabWithProfile(n))),
];

pub fn action_by_name(name: &str) -> Option<Box<dyn Action>> {
    for (prefix, build) in NUMBERED_ACTIONS {
        if let Some(n) = name.strip_prefix(prefix) {
            return Some(build(n.parse::<usize>().ok()?.checked_sub(1)?));
        }
    }
    ACTIONS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, build)| build())
        .or_else(|| ALIASES.iter().find(|(n, _)| *n == name).map(|(_, build)| build()))
}

/// Earlier names that still bind, in `[keybindings]` and by `--action`, to
/// the action they always ran, and aren't listed anywhere: in every
/// released version a tab held terminals only, so the zone splits were the
/// terminal splits (OpenSpec change `zones-mixed-tabs`, decision 4).
const ALIASES: &[(&str, ActionBuilder)] = &[
    ("split_zone_right", || Box::new(SplitTerminalRight)),
    ("split_zone_down", || Box::new(SplitTerminalDown)),
];

/// Bindable action names, for `--list-actions`.
pub fn action_names() -> impl Iterator<Item = String> {
    NUMBERED_ACTIONS
        .iter()
        .map(|(prefix, _)| format!("{prefix}<N>"))
        .chain(ACTIONS.iter().map(|(name, _, _)| name.to_string()))
}

/// The command palette's entries, as (label, action) in table order: every
/// labelled action (the hidden ones, such as the menus' openers, have no
/// label). The workspace keeps those available from the focused tab.
pub fn palette_commands() -> Vec<(&'static str, Box<dyn Action>)> {
    ACTIONS.iter().filter_map(|(_, label, build)| Some(((*label)?, build()))).collect()
}

/// What the active zone says about which commands make sense for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteFacts {
    /// What the active zone holds.
    pub zone: PaletteZone,
    /// It has sent a prompt mark (OSC 133/633 `A`): a shell with
    /// integration runs in it. Never in an agent zone.
    pub prompt_marks: bool,
    /// The config has a terminal profile, and an agent profile: a kind's
    /// split commands are listed only while it has one.
    pub terminal_profiles: bool,
    pub agent_profiles: bool,
    /// The active agent zone's session has options, and a mode option
    /// with two or more choices (OpenSpec change `agents-commands`, flag
    /// 8): Agent Options… and Next Agent Mode are listed only then.
    pub agent_options: bool,
    pub agent_modes: bool,
    /// The active agent zone's profile remembers its options (OpenSpec
    /// change `agents-option-memory`, decision 6): Forget Remembered
    /// Options is listed only then.
    pub agent_forget_options: bool,
    /// The active agent zone's next prompt has attachments (OpenSpec
    /// change `agents-prompt-context`): Clear Attachments is listed only
    /// then.
    pub agent_attachments: bool,
    /// The active agent zone's session has a plan (OpenSpec change
    /// `agents-plans`): Toggle Agent Plan and Dismiss Agent Plan are
    /// listed only then.
    pub agent_plans: bool,
    /// The active agent zone has a message to rewind to, and something to
    /// fork (OpenSpec change `agents-air-session-management`, decision
    /// 10): Rewind Agent Conversation… and Fork Agent Conversation… are
    /// listed only then.
    pub agent_rewind: bool,
    pub agent_fork: bool,
    /// The active agent zone's stopped agent has a conversation it can
    /// continue (OpenSpec change `agents-resume-asks-directory`, decision
    /// 6): Restart Agent and Continue is listed only then.
    pub agent_continue: bool,
    /// The active agent zone shows a subagent, holds a subagent, has a
    /// task it can stop, and has a goal that takes each action (OpenSpec
    /// change `agents-air-background-work`, decisions 10, 12 and 13): Back
    /// to Main Conversation, Next and Previous Subagent, Stop Background
    /// Task…, and Pause, Resume and Clear Agent Goal are listed only then.
    pub agent_back: bool,
    pub agent_subagents: bool,
    pub agent_stop_task: bool,
    pub agent_pause_goal: bool,
    pub agent_resume_goal: bool,
    pub agent_clear_goal: bool,
    /// The active agent zone's `Remote` menu has each row (OpenSpec change
    /// `agents-remote-control`): Turn Agent Remote Control On and Off, and
    /// Copy Remote Control Link, are listed only then.
    pub agent_remote_on: bool,
    pub agent_remote_off: bool,
    pub agent_remote_link: bool,
    /// The active agent zone's `Rules` menu has each row (OpenSpec change
    /// `agents-permission-rules`): Pause and Resume Permission Rules are
    /// listed only then.
    pub agent_pause_rules: bool,
    pub agent_resume_rules: bool,
    /// The conversation the active agent zone shows has a sent file that
    /// can be shown in its folder (OpenSpec change `agents-mcp-server`,
    /// decision 14): Show Sent File in Folder… is listed only then.
    pub agent_sent_file: bool,
    /// That conversation has a picture that was sent (OpenSpec change
    /// `agents-sent-files`): Open Sent Image is listed only then.
    pub agent_sent_image: bool,
}

/// The kind of profile a split command asks for, or `None` for any other
/// action (the two that ask which profile take any).
fn split_kind(action: &dyn Action) -> Option<crate::config::ProfileKind> {
    use crate::config::ProfileKind;
    let terminal: [&dyn Action; 2] = [&SplitTerminalRight, &SplitTerminalDown];
    let agent: [&dyn Action; 2] = [&SplitAgentRight, &SplitAgentDown];
    if terminal.iter().any(|t| action.partial_eq(*t)) {
        Some(ProfileKind::Terminal)
    } else if agent.iter().any(|a| action.partial_eq(*a)) {
        Some(ProfileKind::Agent)
    } else {
        None
    }
}

/// What the active zone holds, for the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteZone {
    Terminal,
    Agent,
}

/// Whether `action` acts on a terminal: its selection, clipboard, links,
/// scrollback, prompts or find bar. An agent zone answers some of the
/// scrolling ones (its own keys reach them), but the palette lists the
/// agent's own commands there instead.
fn acts_on_terminal(action: &dyn Action) -> bool {
    let terminal: [&dyn Action; 19] = [
        &Copy,
        &Paste,
        &PastePrimary,
        &SelectAll,
        &CopyLink,
        &ScrollLineUp,
        &ScrollLineDown,
        &ScrollPageUp,
        &ScrollPageDown,
        &ScrollToTop,
        &ScrollToBottom,
        &ClearScrollback,
        &JumpToPreviousPrompt,
        &JumpToNextPrompt,
        &SelectLastOutput,
        &CopyLastOutput,
        &CopyLastCommand,
        &SendLastOutputToAgent,
        &Find,
    ];
    terminal.iter().any(|t| action.partial_eq(*t))
}

/// Whether `action` reads the marks of a shell with integration, and so does
/// nothing without them: the commands on the last command's line and output.
/// The jump-to-prompt actions aren't among them: they scroll a line instead.
fn needs_prompt_marks(action: &dyn Action) -> bool {
    action.partial_eq(&CopyLastCommand)
        || action.partial_eq(&SelectLastOutput)
        || action.partial_eq(&CopyLastOutput)
        || action.partial_eq(&SendLastOutputToAgent)
}

/// Whether the palette lists `action` for a zone with these `facts`. In a
/// terminal zone, the commands that read shell-integration marks are hidden
/// until a prompt mark has arrived (without one they would do nothing); in
/// an agent zone, every command that acts on a terminal is. A kind's split
/// commands are hidden while the config has no profile of that kind. Every
/// other action is the focused tab's to answer.
pub fn palette_lists(action: &dyn Action, facts: PaletteFacts) -> bool {
    let kind_listed = match split_kind(action) {
        Some(crate::config::ProfileKind::Terminal) => facts.terminal_profiles,
        Some(crate::config::ProfileKind::Agent) => facts.agent_profiles,
        // The conversations commands list an agent profile's (OpenSpec
        // change `agents-session-list`).
        None if action.partial_eq(&AgentContinueConversation) || action.partial_eq(&AgentConversations) => {
            facts.agent_profiles
        }
        // The session's options (OpenSpec change `agents-commands`).
        None if action.partial_eq(&AgentOptions) => facts.agent_options,
        None if action.partial_eq(&AgentNextMode) => facts.agent_modes,
        None if action.partial_eq(&AgentForgetOptions) => facts.agent_forget_options,
        None if action.partial_eq(&AgentClearAttachments) => facts.agent_attachments,
        None if action.partial_eq(&ToggleAgentPlan) || action.partial_eq(&AgentDismissPlan) => facts.agent_plans,
        None if action.partial_eq(&AgentRewind) => facts.agent_rewind,
        None if action.partial_eq(&AgentFork) => facts.agent_fork,
        None if action.partial_eq(&AgentContinue) => facts.agent_continue,
        // Background work (OpenSpec change `agents-air-background-work`).
        None if action.partial_eq(&AgentBackToMain) => facts.agent_back,
        None if action.partial_eq(&AgentNextSubagent) || action.partial_eq(&AgentPreviousSubagent) => {
            facts.agent_subagents
        }
        None if action.partial_eq(&AgentStopTask) => facts.agent_stop_task,
        None if action.partial_eq(&AgentPauseGoal) => facts.agent_pause_goal,
        None if action.partial_eq(&AgentResumeGoal) => facts.agent_resume_goal,
        None if action.partial_eq(&AgentClearGoal) => facts.agent_clear_goal,
        // Remote Control (OpenSpec change `agents-remote-control`).
        None if action.partial_eq(&AgentRemoteControlOn) => facts.agent_remote_on,
        None if action.partial_eq(&AgentRemoteControlOff) => facts.agent_remote_off,
        None if action.partial_eq(&CopyRemoteControlLink) => facts.agent_remote_link,
        // Permission rules (OpenSpec change `agents-permission-rules`).
        None if action.partial_eq(&AgentPauseRules) => facts.agent_pause_rules,
        None if action.partial_eq(&AgentResumeRules) => facts.agent_resume_rules,
        None if action.partial_eq(&AgentShowSentFile) => facts.agent_sent_file,
        None if action.partial_eq(&AgentOpenSentImage) => facts.agent_sent_image,
        None => true,
    };
    kind_listed
        && match facts.zone {
            PaletteZone::Terminal => facts.prompt_marks || !needs_prompt_marks(action),
            // Copy copies the conversation's selection there too (OpenSpec
            // change `agents-chat-selection`, decision 7).
            PaletteZone::Agent => !acts_on_terminal(action) || action.partial_eq(&Copy),
        }
}

/// An action's label as a menu item shows it: its command palette label.
/// `None` for an action without a label.
pub fn menu_label(action: &dyn Action) -> Option<&'static str> {
    ACTIONS.iter().find(|(_, _, build)| build().partial_eq(action)).and_then(|(_, label, _)| *label)
}

/// A row of a menu whose items run actions, such as a tab's or a zone
/// header's menu.
pub enum ActionRow {
    Item { action: Box<dyn Action>, enabled: bool },
    Separator,
}

impl ActionRow {
    pub fn item(action: impl Action, enabled: bool) -> Self {
        Self::Item { action: Box::new(action), enabled }
    }

    /// The action an item runs; a separator runs none.
    pub fn action(&self) -> Option<&dyn Action> {
        match self {
            Self::Item { action, .. } => Some(&**action),
            Self::Separator => None,
        }
    }
}

impl Clone for ActionRow {
    fn clone(&self) -> Self {
        match self {
            Self::Item { action, enabled } => Self::Item { action: action.boxed_clone(), enabled: *enabled },
            Self::Separator => Self::Separator,
        }
    }
}

/// A menu of actions: its entries, each item labelled from the `ACTIONS`
/// table ([`menu_label`]) and keyed by its action's name, with the keys
/// bound to its action, and, by entry index (separators counted), the
/// action each item runs. A `MenuEvent::Selected`'s key is resolved with
/// [`ActionMenu::chosen`].
pub struct ActionMenu {
    pub entries: Vec<brindle_ui::MenuEntry>,
    pub actions: Vec<Option<Box<dyn Action>>>,
}

impl ActionMenu {
    /// The menu of `rows`, item `i` showing `shortcuts[i]` (the keys the
    /// owner found bound to its action; a row past the slice shows none).
    pub fn new(rows: Vec<ActionRow>, shortcuts: &[Option<SharedString>]) -> Self {
        let mut menu = Self { entries: Vec::with_capacity(rows.len()), actions: Vec::with_capacity(rows.len()) };
        for (ix, row) in rows.into_iter().enumerate() {
            match row {
                ActionRow::Item { action, enabled } => {
                    let label = menu_label(&*action).unwrap_or_else(|| action.name());
                    let mut item = brindle_ui::MenuItem::new(label).key(action.name()).disabled(!enabled);
                    item.shortcut = shortcuts.get(ix).cloned().flatten();
                    menu.entries.push(item.into());
                    menu.actions.push(Some(action));
                }
                ActionRow::Separator => {
                    menu.entries.push(brindle_ui::MenuEntry::Separator);
                    menu.actions.push(None);
                }
            }
        }
        menu
    }

    /// The action of entry `ix`, when it is an enabled item.
    pub fn action(&self, ix: usize) -> Option<&dyn Action> {
        self.entries.get(ix).filter(|entry| entry.is_enabled())?;
        self.actions.get(ix)?.as_deref()
    }

    /// The action of the enabled item keyed `key`, as a
    /// `MenuEvent::Selected` names it.
    pub fn chosen(&self, key: &brindle_ui::ItemKey) -> Option<&dyn Action> {
        self.action(brindle_ui::entry_keyed(&self.entries, key)?)
    }
}

/// Default bindings follow GNOME Terminal / kitty conventions so plain
/// ctrl-<letter> always reaches the shell (and the programs in it).
pub(crate) fn default_bindings() -> Vec<KeyBinding> {
    let w = Some("Workspace");
    let t = Some("Terminal");
    let p = Some("Palette");
    let z = Some("ZoneTree");
    let s = Some("SettingsDialog");
    let l = Some("SettingsList");
    let f = Some("FindBar");
    let a = Some("AgentZone");
    let mut bindings = vec![
        KeyBinding::new("ctrl-shift-t", NewTab, w),
        KeyBinding::new("ctrl-shift-w", CloseTab, w),
        // For the same action and context the last binding is the one the
        // command palette shows, so the main key comes last.
        KeyBinding::new("ctrl-pagedown", NextTab, w),
        KeyBinding::new("ctrl-pageup", PrevTab, w),
        KeyBinding::new("ctrl-tab", NextTab, w),
        KeyBinding::new("ctrl-shift-tab", PrevTab, w),
        KeyBinding::new("ctrl-shift-pagedown", MoveTabRight, w),
        KeyBinding::new("ctrl-shift-pageup", MoveTabLeft, w),
        KeyBinding::new("ctrl-shift-q", Quit, w),
        KeyBinding::new("ctrl-shift-p", OpenCommandPalette, w),
        KeyBinding::new("ctrl-shift-space", OpenProfilePicker, w),
        KeyBinding::new("ctrl-shift-r", ReloadConfig, w),
        KeyBinding::new("ctrl-,", OpenConfig, w),
        // GPUI reports shift-, as `<` (without shift) on US-style layouts;
        // the readable spelling comes last so the palette shows it.
        KeyBinding::new("ctrl-<", OpenSettings, w),
        KeyBinding::new("ctrl-shift-,", OpenSettings, w),
        // Not shadcn's ctrl-b, which is tmux's prefix in a terminal: a
        // window command, global in the window (OpenSpec change
        // `ui-sidebar`, G-SB5).
        KeyBinding::new("ctrl-shift-b", ToggleSidebar, w),
        KeyBinding::new("ctrl-+", IncreaseFontSize, w),
        KeyBinding::new("ctrl-shift-=", IncreaseFontSize, w),
        KeyBinding::new("ctrl-=", IncreaseFontSize, w),
        KeyBinding::new("ctrl--", DecreaseFontSize, w),
        KeyBinding::new("ctrl-0", ResetFontSize, w),
        KeyBinding::new("shift-insert", Paste, t),
        KeyBinding::new("ctrl-insert", Copy, t),
        KeyBinding::new("ctrl-shift-c", Copy, t),
        KeyBinding::new("ctrl-shift-v", Paste, t),
        KeyBinding::new("ctrl-shift-a", SelectAll, t),
        KeyBinding::new("shift-pageup", ScrollPageUp, t),
        KeyBinding::new("shift-pagedown", ScrollPageDown, t),
        // Prompt jumps fall back to scrolling one line in a terminal with
        // no shell-integration marks.
        KeyBinding::new("ctrl-shift-up", JumpToPreviousPrompt, t),
        KeyBinding::new("ctrl-shift-down", JumpToNextPrompt, t),
        KeyBinding::new("shift-home", ScrollToTop, t),
        KeyBinding::new("shift-end", ScrollToBottom, t),
        KeyBinding::new("ctrl-shift-k", ClearScrollback, t),
        KeyBinding::new("ctrl-shift-f", Find, t),
        KeyBinding::new("enter", FindNext, f),
        KeyBinding::new("shift-enter", FindPrevious, f),
        KeyBinding::new("escape", FindClose, f),
        KeyBinding::new("alt-c", FindToggleCase, f),
        KeyBinding::new("alt-r", FindToggleRegex, f),
        KeyBinding::new("ctrl-shift-e", SplitTerminalRight, z),
        KeyBinding::new("ctrl-shift-o", SplitTerminalDown, z),
        KeyBinding::new("ctrl-shift-alt-e", SplitAgentRight, z),
        KeyBinding::new("ctrl-shift-alt-o", SplitAgentDown, z),
        KeyBinding::new("ctrl-shift-x", CloseZone, z),
        KeyBinding::new("alt-left", FocusZoneLeft, z),
        KeyBinding::new("alt-right", FocusZoneRight, z),
        KeyBinding::new("alt-up", FocusZoneUp, z),
        KeyBinding::new("alt-down", FocusZoneDown, z),
        // An agent zone: escape stops the turn (the prompt input's own
        // escape does while it shows the stop button, and passes it on
        // otherwise), and the page keys scroll the conversation. Enter and
        // shift-enter are the prompt input's and its text area's.
        KeyBinding::new("escape", AgentCancel, a),
        // A question card's steps. Ctrl-pagedown and ctrl-pageup are the
        // WAI-ARIA tab panel's keys for the next and previous tab from
        // inside a panel, and the settings dialog's "next section"; no text
        // input binds them, so they take nothing from editing. `AgentQuestion`
        // is the card's own key context, nearer than `Workspace`, so they
        // shadow `NextTab` and `PrevTab` only while focus is in the card;
        // ctrl-tab is left to the window, which still switches tabs from
        // there (OpenSpec change `agents-question-steps`, decision 4).
        KeyBinding::new("ctrl-pagedown", QuestionNextStep, Some("AgentQuestion")),
        KeyBinding::new("ctrl-pageup", QuestionPrevStep, Some("AgentQuestion")),
        KeyBinding::new("shift-pageup", ScrollPageUp, a),
        KeyBinding::new("shift-pagedown", ScrollPageDown, a),
        // Copy copies the conversation's selection (OpenSpec change
        // `agents-chat-selection`, decision 7): the prompt input's text area
        // passes its copy keys on while nothing in it is selected.
        KeyBinding::new("ctrl-insert", Copy, a),
        KeyBinding::new("ctrl-shift-c", Copy, a),
        KeyBinding::new("ctrl-c", Copy, a),
        // A palette's list keys and escape come from its command list
        // (`UiList`, `UiCommand`) and overlay (`UiLayer`). The host adds
        // the sessions palette's kill, and enter for a prompt, which submits
        // as a one-field form does (a list's `UiList` enter is nearer).
        KeyBinding::new("ctrl-shift-delete", PickerKill, p),
        KeyBinding::new("tab", PickerComplete, Some("PaletteComplete")),
        KeyBinding::new("enter", brindle_ui::ListConfirm, p),
        // The section buttons are Tab stops of their own, as shadcn's
        // sidebar menu has them: no key here moves between them, and the
        // `settings_section_*` actions stay unbound for `--action` and user
        // bindings.
        // The theme and profile lists: one Tab stop each, whose keys move
        // the selection.
        KeyBinding::new("up", SettingsUp, l),
        KeyBinding::new("down", SettingsDown, l),
        KeyBinding::new("ctrl-p", SettingsUp, l),
        KeyBinding::new("ctrl-n", SettingsDown, l),
        KeyBinding::new("home", SettingsFirst, l),
        KeyBinding::new("end", SettingsLast, l),
        // Tab comes from the focus scope around the dialog (`UiFocusScope`),
        // escape from here: the dialog is a tab's body, with no overlay
        // (`UiLayer`) to bind it, and it steps back, never closes. Enter on a
        // focused button reaches the button.
        KeyBinding::new("escape", brindle_ui::Dismiss, s),
        KeyBinding::new("enter", SettingsConfirm, s),
        // ctrl-tab, ctrl-shift-tab, ctrl-pagedown and ctrl-pageup are the
        // window's, here as in any tab: the sections change by enter or
        // space on a section's button, or by a click (each button is a Tab
        // stop of its own, and up and down do nothing there).
        KeyBinding::new("alt-up", SettingsMoveUp, s),
        KeyBinding::new("alt-down", SettingsMoveDown, s),
        // The dialog's selects and checkbox keep their own keys (enter,
        // space, up and down open a select's menu; space ticks a checkbox),
        // and left and right do nothing on them.
    ];
    // The text inputs' keys, in the `TextInput` context.
    bindings.extend(brindle_ui::default_bindings());
    // gpui builds default bindings from static text only.
    const ALT: [&str; 9] = ["alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9"];
    const CTRL_ALT: [&str; 9] = [
        "ctrl-alt-1", "ctrl-alt-2", "ctrl-alt-3", "ctrl-alt-4", "ctrl-alt-5", "ctrl-alt-6", "ctrl-alt-7", "ctrl-alt-8",
        "ctrl-alt-9",
    ];
    for (n, (alt, ctrl_alt)) in (1..=9).zip(ALT.into_iter().zip(CTRL_ALT)) {
        let target = if n == 9 { TabTarget::Last } else { TabTarget::Nth(n - 1) };
        bindings.push(KeyBinding::new(alt, ActivateTab(target), w));
        bindings.push(KeyBinding::new(ctrl_alt, NewTabWithProfile(n - 1), w));
    }
    bindings
}

/// The operating system whose conventions keys are read and printed in:
/// gpui names the platform modifier `super-` on Linux and `win-` on
/// Windows, and resolves `secondary-` by it. The same answer as the app's
/// `platform_info`, for code that has no `App` (argument parsing, logs).
pub(crate) fn host_os() -> gpui::OperatingSystem {
    match std::env::consts::OS {
        "windows" => gpui::OperatingSystem::Windows,
        "linux" => gpui::OperatingSystem::Linux,
        "freebsd" => gpui::OperatingSystem::FreeBsd,
        "macos" => gpui::OperatingSystem::Mac,
        _ => gpui::OperatingSystem::Unknown,
    }
}

/// Binds the default keys, then the config's `[keybindings]` over them, and
/// returns what it couldn't bind (an unknown action, keys that don't parse)
/// for the window's config line.
pub fn bind_keys(cx: &mut App) -> Vec<ConfigFinding> {
    cx.clear_key_bindings();
    cx.bind_keys(default_bindings());
    let user: Vec<(String, String)> = Settings::get(cx)
        .config
        .keybindings
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let (bindings, findings) = user_bindings(&user, cx);
    cx.bind_keys(bindings);
    findings
}

/// The bindings for the config's `(keys, action name)` pairs, in the
/// innermost context so they beat the defaults, and a finding for each pair
/// that can't be bound. Binding a key to `none` is a binding (it frees the
/// key for the program), not a finding. `cx` gives the keyboard layout and
/// the operating system the keys are read in.
///
/// A config key acts where its action's default acts (`configuration`
/// "Keybinding overrides", design D18): in a terminal, and, for a window-wide
/// action, in `Workspace` too, so it works in a settings tab or an agent zone;
/// `none` by its key. A key that types text stays in a terminal.
pub fn user_bindings(user: &[(String, String)], cx: &App) -> (Vec<KeyBinding>, Vec<ConfigFinding>) {
    let wide = WindowWide::of(&default_bindings());
    let load = |keys: &str, name: &str, context: &str| {
        let action = action_by_name(name)?;
        let context = gpui::KeyBindingContextPredicate::parse(context).unwrap();
        Some(KeyBinding::load(keys, action, Some(context.into()), false, None, cx))
    };
    let mut bindings = Vec::new();
    let mut findings = Vec::new();
    for (keys, name) in user {
        let Some(terminal) = load(keys, name, "Terminal") else {
            findings.push(ConfigFinding::UnknownAction { keys: keys.clone(), action: name.clone() });
            continue;
        };
        match terminal {
            Ok(binding) => {
                let first = binding.keystrokes().first().map(|k| k.inner().clone());
                let in_window = first.is_some_and(|first| {
                    !types_text(&first) && wide.acts_in_window(name, &keys_text(&binding))
                });
                bindings.push(binding);
                if in_window && let Some(Ok(binding)) = load(keys, name, "Workspace") {
                    bindings.push(binding);
                }
            }
            Err(err) => findings.push(ConfigFinding::InvalidKeys { keys: keys.clone(), error: err.to_string() }),
        }
    }
    (bindings, findings)
}

/// What the default bindings say acts anywhere in the window, in the
/// `Workspace` context: the actions bound there, and the keys bound there
/// (what a config `none` is judged by, as it names no action).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WindowWide {
    actions: Vec<&'static str>,
    keys: Vec<SharedString>,
}

impl WindowWide {
    /// What `defaults` bind in `Workspace`.
    pub(crate) fn of(defaults: &[KeyBinding]) -> Self {
        let workspace = gpui::KeyBindingContextPredicate::parse("Workspace").unwrap();
        let mut wide = Self::default();
        for binding in defaults.iter().filter(|b| b.predicate().is_some_and(|p| *p == workspace)) {
            let (name, keys) = (binding.action().name(), keys_text(binding));
            if !wide.actions.contains(&name) {
                wide.actions.push(name);
            }
            if !wide.keys.contains(&keys) {
                wide.keys.push(keys);
            }
        }
        wide
    }

    /// Whether the config's `keys`, bound to the action named `name`, also act
    /// in the whole window: for an action with a `Workspace` default, and for
    /// `none` when a default binds that key there.
    pub(crate) fn acts_in_window(&self, name: &str, keys: &str) -> bool {
        match action_by_name(name) {
            Some(action) if action.partial_eq(&NoAction) => self.keys.iter().any(|k| k.as_ref() == keys),
            Some(action) => self.actions.contains(&action.name()),
            None => false,
        }
    }
}

/// Whether pressing `first` types text on its own: no ctrl, alt or platform
/// modifier, and not a function key. Such a key can't also be a window
/// command, or it couldn't be typed in a text field or a prompt.
pub(crate) fn types_text(first: &gpui::Keystroke) -> bool {
    let m = &first.modifiers;
    let function_key = first.key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    !(m.control || m.alt || m.platform || function_key)
}

/// The keys that run `action` in the element `focus`, as the palettes show them.
pub(crate) fn shortcut(action: &dyn Action, focus: &FocusHandle, window: &Window) -> Option<SharedString> {
    let binding = window.highest_precedence_binding_for_action_in(action, focus)?;
    Some(keys_text(&binding))
}

/// A binding's keystrokes as the keymap prints them (`ctrl-alt-1`), with a
/// space between strokes.
pub(crate) fn keys_text(binding: &KeyBinding) -> SharedString {
    binding.keystrokes().iter().map(|k| k.unparse(host_os())).collect::<Vec<_>>().join(" ").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
    }

    /// [`user_bindings`] for `list`, in a test app.
    fn bound(list: &[(&str, &str)]) -> (Vec<KeyBinding>, Vec<ConfigFinding>) {
        gpui::TestAppContext::single().update(|cx| user_bindings(&pairs(list), cx))
    }

    /// A zone's facts in a config with profiles of both kinds.
    fn both_kinds(zone: PaletteZone) -> PaletteFacts {
        PaletteFacts {
            zone,
            prompt_marks: false,
            terminal_profiles: true,
            agent_profiles: true,
            agent_options: true,
            agent_modes: true,
            agent_forget_options: true,
            agent_attachments: true,
            agent_plans: true,
            agent_rewind: true,
            agent_fork: true,
            agent_continue: true,
            agent_back: true,
            agent_subagents: true,
            agent_stop_task: true,
            agent_pause_goal: true,
            agent_resume_goal: true,
            agent_clear_goal: true,
            agent_remote_on: true,
            agent_remote_off: true,
            agent_remote_link: true,
            agent_pause_rules: true,
            agent_resume_rules: true,
            agent_sent_file: true,
            agent_sent_image: true,
        }
    }

    /// OpenSpec change `agents-permission-rules`, task 6.2: each command only
    /// while the zone's menu has its row, and with no default key.
    #[test]
    fn the_palette_lists_the_permission_rules_commands_while_each_applies() {
        let listed = |pause, resume| -> Vec<&'static str> {
            let facts = PaletteFacts { agent_pause_rules: pause, agent_resume_rules: resume, ..both_kinds(PaletteZone::Agent) };
            palette_commands()
                .into_iter()
                .filter(|(label, action)| label.contains("Permission Rules") && palette_lists(action.as_ref(), facts))
                .map(|(label, _)| label)
                .collect()
        };
        assert!(listed(false, false).is_empty());
        assert_eq!(listed(true, false), ["Pause Permission Rules"]);
        assert_eq!(listed(false, true), ["Resume Permission Rules"]);
        let keys = default_bindings();
        for action in [&AgentPauseRules as &dyn Action, &AgentResumeRules] {
            assert!(keys.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// OpenSpec change `agents-remote-control`, task 5.2: each command only
    /// while the zone's menu has its row.
    #[test]
    fn the_palette_lists_remote_controls_commands_while_each_applies() {
        let listed = |facts: PaletteFacts| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(label, _)| label.contains("Remote Control"))
                .filter(|(_, action)| palette_lists(action.as_ref(), facts))
                .map(|(label, _)| label)
                .collect()
        };
        let all = both_kinds(PaletteZone::Agent);
        let none = PaletteFacts { agent_remote_on: false, agent_remote_off: false, agent_remote_link: false, ..all };
        assert!(listed(none).is_empty());
        assert_eq!(listed(PaletteFacts { agent_remote_on: true, ..none }), ["Turn Agent Remote Control On"]);
        assert_eq!(
            listed(PaletteFacts { agent_remote_off: true, agent_remote_link: true, ..none }),
            ["Turn Agent Remote Control Off", "Copy Remote Control Link"]
        );
        let keys = default_bindings();
        for action in [&AgentRemoteControlOn as &dyn Action, &AgentRemoteControlOff, &CopyRemoteControlLink] {
            assert!(keys.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-mcp-server`, decision 14: Show Sent File in Folder… only
    /// while a sent file leads somewhere, never in a terminal zone, and
    /// with no default key.
    #[test]
    fn the_sent_file_command_is_listed_only_while_a_file_can_be_shown() {
        let command = &AgentShowSentFile as &dyn Action;
        let all = both_kinds(PaletteZone::Agent);
        assert!(palette_lists(command, all));
        assert!(!palette_lists(command, PaletteFacts { agent_sent_file: false, ..all }));
        assert_eq!(menu_label(command), Some("Show Sent File in Folder…"));
        assert!(!default_bindings().iter().any(|binding| binding.action().partial_eq(command)));
    }

    /// `agents-sent-files`, "The image view": Open Sent Image only while a
    /// picture was sent, never in a terminal zone, and with no default key.
    #[test]
    fn the_sent_image_command_is_listed_only_while_there_is_one() {
        let command = &AgentOpenSentImage as &dyn Action;
        let all = both_kinds(PaletteZone::Agent);
        assert!(palette_lists(command, all));
        assert!(!palette_lists(command, PaletteFacts { agent_sent_image: false, ..all }));
        assert_eq!(menu_label(command), Some("Open Sent Image"));
        assert!(!default_bindings().iter().any(|binding| binding.action().partial_eq(command)));
    }

    /// `agents-air-background-work` 6.3: each background-work command only
    /// while it applies, never in a terminal zone; no Stop All Background
    /// Work, and no default keys.
    #[test]
    fn the_background_work_commands_are_listed_only_while_they_apply() {
        use std::any::TypeId;
        let ours = [
            TypeId::of::<AgentBackToMain>(),
            TypeId::of::<AgentNextSubagent>(),
            TypeId::of::<AgentPreviousSubagent>(),
            TypeId::of::<AgentStopTask>(),
            TypeId::of::<AgentPauseGoal>(),
            TypeId::of::<AgentResumeGoal>(),
            TypeId::of::<AgentClearGoal>(),
        ];
        let listed = |facts: PaletteFacts| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| ours.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let all = both_kinds(PaletteZone::Agent);
        assert_eq!(
            listed(all),
            [
                "Back to Main Conversation",
                "Next Subagent",
                "Previous Subagent",
                "Stop Background Task…",
                "Pause Agent Goal",
                "Resume Agent Goal",
                "Clear Agent Goal",
            ]
        );
        let none = PaletteFacts {
            agent_back: false,
            agent_subagents: false,
            agent_stop_task: false,
            agent_pause_goal: false,
            agent_resume_goal: false,
            agent_clear_goal: false,
            ..all
        };
        assert!(listed(none).is_empty());
        assert_eq!(listed(PaletteFacts { agent_back: true, ..none }), ["Back to Main Conversation"]);
        assert_eq!(listed(PaletteFacts { agent_subagents: true, ..none }), ["Next Subagent", "Previous Subagent"]);
        assert_eq!(listed(PaletteFacts { agent_stop_task: true, ..none }), ["Stop Background Task…"]);
        assert_eq!(
            listed(PaletteFacts { agent_pause_goal: true, agent_clear_goal: true, ..none }),
            ["Pause Agent Goal", "Clear Agent Goal"]
        );
        assert_eq!(listed(PaletteFacts { agent_resume_goal: true, ..none }), ["Resume Agent Goal"]);
        let labels: Vec<&str> = palette_commands().into_iter().map(|(l, _)| l).collect();
        assert!(!labels.iter().any(|l| l.starts_with("Stop All")), "{labels:?}");
        let keys = default_bindings();
        for action in [
            &AgentBackToMain as &dyn Action,
            &AgentNextSubagent,
            &AgentPreviousSubagent,
            &AgentStopTask,
            &AgentPauseGoal,
            &AgentResumeGoal,
            &AgentClearGoal,
        ] {
            assert!(!keys.iter().any(|b| b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-air-session-management` 6.4: Rewind Agent Conversation…
    /// and Fork Agent Conversation… only while the agent zone has a row
    /// for each, never in a terminal zone; no archive or rename actions,
    /// and no default keys.
    #[test]
    fn the_rewind_and_fork_commands_are_listed_only_while_they_can_run() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let agent_zone = [TypeId::of::<AgentRewind>(), TypeId::of::<AgentFork>()];
        let both = both_kinds(PaletteZone::Agent);
        assert_eq!(listed(both, &agent_zone), ["Rewind Agent Conversation…", "Fork Agent Conversation…"]);
        assert_eq!(listed(PaletteFacts { agent_rewind: false, ..both }, &agent_zone), ["Fork Agent Conversation…"]);
        assert_eq!(listed(PaletteFacts { agent_fork: false, ..both }, &agent_zone), ["Rewind Agent Conversation…"]);
        let none = PaletteFacts { agent_rewind: false, agent_fork: false, ..both };
        assert!(listed(none, &agent_zone).is_empty());
        let labels: Vec<&str> = palette_commands().into_iter().map(|(l, _)| l).collect();
        assert!(!labels.iter().any(|l| l.starts_with("Archive") || l.starts_with("Rename Agent")), "{labels:?}");
        let keys = default_bindings();
        for action in [&AgentRewind as &dyn Action, &AgentFork] {
            assert!(!keys.iter().any(|b| b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-plans` 6.2 and 6.2a: Toggle Agent Plan and Dismiss Agent
    /// Plan only while the agent zone's session has a plan, never in a
    /// terminal zone; no default keys.
    #[test]
    fn the_plan_commands_are_listed_only_with_a_plan() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let agent_zone = [TypeId::of::<ToggleAgentPlan>(), TypeId::of::<AgentDismissPlan>()];
        let planned = both_kinds(PaletteZone::Agent);
        assert_eq!(listed(planned, &agent_zone), ["Toggle Agent Plan", "Dismiss Agent Plan"]);
        assert!(listed(PaletteFacts { agent_plans: false, ..planned }, &agent_zone).is_empty(), "no plan");
        // A terminal zone has no agent view to answer them, and its facts
        // never say plans.
        let terminal = PaletteFacts { zone: PaletteZone::Terminal, agent_plans: false, ..planned };
        assert!(listed(terminal, &agent_zone).is_empty());
        let bindings = default_bindings();
        for action in [&ToggleAgentPlan as &dyn Action, &AgentDismissPlan] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-ui-reference-gaps` 5.6: Previous Tool Call and Next Tool
    /// Call are an agent zone's, never a terminal's; Toggle Tool Details is
    /// gone; none has a default key.
    #[test]
    fn the_tool_call_commands_are_listed_in_an_agent_zone() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let agent_zone = [TypeId::of::<AgentPreviousToolCall>(), TypeId::of::<AgentNextToolCall>()];
        assert_eq!(listed(both_kinds(PaletteZone::Agent), &agent_zone), ["Previous Tool Call", "Next Tool Call"]);
        // A terminal zone has no agent view to answer them; nothing hides
        // them from an agent zone's.
        assert_eq!(listed(PaletteFacts { agent_plans: false, ..both_kinds(PaletteZone::Agent) }, &agent_zone).len(), 2);
        assert!(palette_commands().iter().all(|(label, _)| *label != "Toggle Tool Details"));
        assert!(ACTIONS.iter().all(|(name, _, _)| *name != "toggle_agent_tool_details"));
        let bindings = default_bindings();
        for action in [&AgentPreviousToolCall as &dyn Action, &AgentNextToolCall] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-table-copy` 2.1: the two table commands are in the palette by
    /// their labels, named in the config as `copy_last_table_*`, with no
    /// default key (the keymap lists only what the user binds).
    #[test]
    fn the_last_table_commands_are_listed_with_no_key() {
        let listed: Vec<(&str, Option<&str>)> =
            ACTIONS.iter().filter(|(name, _, _)| name.starts_with("copy_last_table")).map(|(name, label, _)| (*name, *label)).collect();
        assert_eq!(
            listed,
            [("copy_last_table_markdown", Some("Copy Last Table as Markdown")), ("copy_last_table_html", Some("Copy Last Table as HTML"))]
        );
        let labels: Vec<&str> = palette_commands().iter().map(|(label, _)| *label).collect();
        assert!(labels.contains(&"Copy Last Table as Markdown") && labels.contains(&"Copy Last Table as HTML"));
        let bindings = default_bindings();
        for action in [&CopyLastTableMarkdown as &dyn Action, &CopyLastTableHtml] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-prompt-context` 6.2 and 6.4: Attach File… is an agent
    /// zone's, Clear Attachments is listed only with attachments, and Send
    /// Last Command Output to Agent is a terminal's once it has a prompt
    /// mark, as Copy Last Command Output is; none has a default key.
    #[test]
    fn the_attachment_commands_are_listed_where_they_act() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let agent_zone =
            [TypeId::of::<AgentAttachFile>(), TypeId::of::<AgentClearAttachments>(), TypeId::of::<AgentPasteImage>()];
        let agent = PaletteFacts { agent_attachments: false, ..both_kinds(PaletteZone::Agent) };
        assert_eq!(listed(agent, &agent_zone), ["Attach File…", "Paste Image"]);
        let attached = PaletteFacts { agent_attachments: true, ..agent };
        assert_eq!(listed(attached, &agent_zone), ["Attach File…", "Clear Attachments", "Paste Image"]);
        let terminal = [TypeId::of::<SendLastOutputToAgent>()];
        let marked = PaletteFacts { prompt_marks: true, ..both_kinds(PaletteZone::Terminal) };
        assert_eq!(listed(marked, &terminal), ["Send Last Command Output to Agent"]);
        assert!(listed(PaletteFacts { prompt_marks: false, ..marked }, &terminal).is_empty(), "no prompt mark");
        assert!(listed(both_kinds(PaletteZone::Agent), &terminal).is_empty(), "an agent zone's palette");
        let bindings = default_bindings();
        for action in [&AgentAttachFile as &dyn Action, &AgentClearAttachments, &AgentPasteImage, &SendLastOutputToAgent] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-commands` 6.3: Agent Options… only while the agent zone's
    /// session has options, Next Agent Mode only with a mode to step; no
    /// default keys.
    #[test]
    fn the_option_commands_are_listed_only_with_options() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let agent_zone = [TypeId::of::<AgentOptions>(), TypeId::of::<AgentNextMode>()];
        let agent = PaletteFacts { agent_options: false, agent_modes: false, ..both_kinds(PaletteZone::Agent) };
        assert!(listed(agent, &agent_zone).is_empty(), "no options");
        let options = PaletteFacts { agent_options: true, ..agent };
        assert_eq!(listed(options, &agent_zone), ["Agent Options…"], "options without a mode to step");
        let modes = PaletteFacts { agent_options: true, agent_modes: true, ..agent };
        assert_eq!(listed(modes, &agent_zone), ["Agent Options…", "Next Agent Mode"]);
        // A terminal zone has no agent view to answer them (nothing makes
        // them available there), and its facts never say options.
        assert!(listed(PaletteFacts { zone: PaletteZone::Terminal, ..agent }, &agent_zone).is_empty());
        let bindings = default_bindings();
        for action in [&AgentOptions as &dyn Action, &AgentNextMode] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// `agents-option-memory` 3.3: Forget Remembered Options only while
    /// the active agent zone's profile remembers its options; no default
    /// key. The workspace answers it, so it is available in any zone.
    #[test]
    fn forget_remembered_options_is_listed_only_for_a_remembering_profile() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| a.as_any().type_id() == TypeId::of::<AgentForgetOptions>())
                .map(|(l, _)| l)
                .collect()
        };
        let remembering = both_kinds(PaletteZone::Agent);
        assert_eq!(listed(remembering), ["Forget Remembered Options"]);
        assert!(listed(PaletteFacts { agent_forget_options: false, ..remembering }).is_empty());
        let terminal = PaletteFacts { agent_forget_options: false, ..both_kinds(PaletteZone::Terminal) };
        assert!(listed(terminal).is_empty(), "a terminal zone's facts never say so");
        assert!(default_bindings().iter().all(|b| !b.action().partial_eq(&AgentForgetOptions)));
    }

    /// A kind's two split commands are listed only while the config has a
    /// profile of that kind; the two that ask which profile stay listed.
    #[test]
    fn a_kinds_split_commands_are_listed_only_with_a_profile_of_it() {
        let listed = |facts| -> Vec<&'static str> {
            palette_commands().into_iter().filter(|(_, a)| palette_lists(&**a, facts)).map(|(l, _)| l).collect()
        };
        let terminal = ["Split Terminal Right", "Split Terminal Down"];
        let agent = ["Split Agent Right", "Split Agent Down"];
        let asking = ["Split Right With Profile…", "Split Down With Profile…"];
        for zone in [PaletteZone::Terminal, PaletteZone::Agent] {
            let both = listed(both_kinds(zone));
            let no_agent = listed(PaletteFacts { agent_profiles: false, ..both_kinds(zone) });
            let no_terminal = listed(PaletteFacts { terminal_profiles: false, ..both_kinds(zone) });
            for label in terminal.iter().chain(&agent).chain(&asking) {
                assert!(both.contains(label), "{label} with both kinds");
            }
            for label in agent {
                assert!(!no_agent.contains(&label), "{label} without an agent profile");
                assert!(no_terminal.contains(&label), "{label} without a terminal profile");
            }
            for label in terminal {
                assert!(no_agent.contains(&label), "{label} without an agent profile");
                assert!(!no_terminal.contains(&label), "{label} without a terminal profile");
            }
            for label in asking {
                assert!(no_agent.contains(&label) && no_terminal.contains(&label), "{label} stays listed");
            }
        }
    }

    /// The zone splits' earlier names still run the terminal splits, in
    /// `[keys]` and `--action`, but no list shows them.
    #[test]
    fn the_old_split_names_run_the_terminal_splits_unlisted() {
        for (old, new) in [("split_zone_right", &SplitTerminalRight as &dyn Action), ("split_zone_down", &SplitTerminalDown)] {
            assert!(action_by_name(old).is_some_and(|a| a.partial_eq(new)), "{old}");
            assert!(!action_names().any(|n| n == old), "{old} is listed");
            let (bindings, findings) = bound(&[("ctrl-shift-y", old)]);
            assert!(findings.is_empty(), "{findings:?}");
            assert!(bindings[0].action().partial_eq(new), "{old} binds the terminal split");
        }
        let names: Vec<String> = action_names().collect();
        for name in [
            "split_terminal_right",
            "split_terminal_down",
            "split_agent_right",
            "split_agent_down",
            "split_right_with_profile",
            "split_down_with_profile",
        ] {
            assert!(names.iter().any(|n| n == name), "{name} isn't listed");
            assert!(action_by_name(name).is_some(), "{name}");
        }
        assert_eq!(menu_label(&SplitAgentRight), Some("Split Agent Right"));
        assert_eq!(menu_label(&SplitRightWithProfile), Some("Split Right With Profile…"));
    }

    /// The two that ask which profile have no default key.
    #[test]
    fn the_asking_splits_have_no_default_key() {
        for binding in default_bindings() {
            assert!(!binding.action().partial_eq(&SplitRightWithProfile), "split_right_with_profile is bound");
            assert!(!binding.action().partial_eq(&SplitDownWithProfile), "split_down_with_profile is bound");
        }
    }

    #[test]
    fn an_unknown_action_is_a_finding() {
        let (bindings, findings) =
            bound(&[("ctrl-shift-y", "split_zone_rihgt"), ("ctrl-shift-u", "split_zone_right")]);
        assert_eq!(bindings.len(), 1);
        assert_eq!(
            findings,
            [ConfigFinding::UnknownAction { keys: "ctrl-shift-y".into(), action: "split_zone_rihgt".into() }]
        );
    }

    /// `agents-ui-reference-gaps` 5.7: a binding to the removed
    /// `toggle_agent_tool_details` is named as unknown; the new actions bind.
    #[test]
    fn a_binding_to_toggle_tool_details_is_unknown() {
        let (bindings, findings) = bound(&[
            ("ctrl-shift-y", "toggle_agent_tool_details"),
            ("ctrl-alt-up", "agent_previous_tool_call"),
            ("ctrl-alt-down", "agent_next_tool_call"),
        ]);
        assert_eq!(bindings.len(), 2);
        assert_eq!(
            findings,
            [ConfigFinding::UnknownAction { keys: "ctrl-shift-y".into(), action: "toggle_agent_tool_details".into() }]
        );
    }

    #[test]
    fn invalid_keys_are_a_finding() {
        let (bindings, findings) = bound(&[("ctrl-a-b", "split_zone_right")]);
        assert!(bindings.is_empty());
        assert!(
            matches!(findings.as_slice(), [ConfigFinding::InvalidKeys { keys, .. }] if keys == "ctrl-a-b"),
            "{findings:?}"
        );
    }

    #[test]
    fn none_unbinds_and_is_not_a_finding() {
        let (bindings, findings) = bound(&[("ctrl-shift-t", "none")]);
        assert!(findings.is_empty(), "{findings:?}");
        // ctrl-shift-t is a `Workspace` default, so `none` frees it there too.
        assert_eq!(contexts(&bindings), ["Terminal", "Workspace"]);
        assert!(bindings.iter().all(|binding| binding.action().partial_eq(&NoAction)));
        // A key no default binds in `Workspace` stays in the terminal.
        let (bindings, _) = bound(&[("ctrl-alt-x", "none"), ("ctrl-shift-c", "none")]);
        assert_eq!(contexts(&bindings), ["Terminal", "Terminal"], "none is judged by its key");
    }

    /// The contexts a list of bindings acts in, in order.
    fn contexts(bindings: &[KeyBinding]) -> Vec<String> {
        bindings.iter().map(|b| format!("{}", b.predicate().expect("a context"))).collect()
    }

    /// Design D18: a window-wide action's config key acts in `Workspace` too.
    /// The set comes from the defaults: an action with a `Workspace` default.
    #[test]
    fn a_window_wide_actions_key_is_bound_in_the_window_too() {
        let wide = WindowWide::of(&default_bindings());
        for name in ["new_tab", "next_tab", "toggle_sidebar", "open_command_palette", "open_settings"] {
            assert!(wide.acts_in_window(name, "ctrl-alt-n"), "{name} is window-wide");
        }
        for name in ["copy", "paste"] {
            assert!(action_by_name(name).is_some(), "{name} exists");
            assert!(!wide.acts_in_window(name, "ctrl-alt-n"), "{name} is a terminal action");
        }
        let (bindings, findings) = bound(&[("ctrl-alt-n", "new_tab"), ("ctrl-alt-s", "toggle_sidebar")]);
        assert!(findings.is_empty(), "{findings:?}");
        assert_eq!(contexts(&bindings), ["Terminal", "Workspace", "Terminal", "Workspace"]);
        // The config key's action is the one named, in both.
        assert!(bindings[0].action().partial_eq(&NewTab) && bindings[1].action().partial_eq(&NewTab));
        assert!(bindings[3].action().partial_eq(&ToggleSidebar));
    }

    /// A terminal action's key stays in the terminal: `copy` has no
    /// `Workspace` default.
    #[test]
    fn a_terminal_actions_key_stays_in_the_terminal() {
        let (bindings, _) = bound(&[("ctrl-alt-c", "copy")]);
        assert_eq!(contexts(&bindings), ["Terminal"]);
    }

    /// `none` names no action, so it is judged by its key: one a default
    /// binds in `Workspace` frees it there (the settings tab's ctrl-shift-b
    /// stays put), one no default binds there acts in the terminal alone.
    #[test]
    fn none_follows_the_keys_default_context() {
        let wide = WindowWide::of(&default_bindings());
        assert!(wide.acts_in_window("none", "ctrl-shift-b"));
        assert!(!wide.acts_in_window("none", "ctrl-alt-x"));
        assert!(!wide.acts_in_window("no_such_action", "ctrl-shift-b"));
        let (bindings, _) = bound(&[("ctrl-shift-b", "none")]);
        assert_eq!(contexts(&bindings), ["Terminal", "Workspace"]);
    }

    /// A key that types text, one with no ctrl, alt or platform modifier and
    /// no function key, stays in the terminal alone, or it couldn't be typed
    /// in a text field or a prompt.
    #[test]
    fn a_key_that_types_text_stays_in_the_terminal() {
        let types = |keys: &str| types_text(&gpui::Keystroke::parse_with_os(keys, host_os()).unwrap());
        for keys in ["b", "shift-b", "escape", "tab", "pagedown", "space"] {
            assert!(types(keys), "{keys}");
        }
        for keys in ["ctrl-b", "alt-b", "ctrl-shift-b", "cmd-b", "f5", "shift-f12", "ctrl-alt-n"] {
            assert!(!types(keys), "{keys}");
        }
        let (bindings, _) = bound(&[("b", "toggle_sidebar"), ("f5", "toggle_sidebar"), ("ctrl-b", "toggle_sidebar")]);
        assert_eq!(contexts(&bindings), ["Terminal", "Terminal", "Workspace", "Terminal", "Workspace"]);
    }

    #[test]
    fn every_listed_action_resolves() {
        for name in action_names() {
            let name = name.replace("<N>", "3");
            assert!(action_by_name(&name).is_some(), "{name}");
        }
        assert!(action_by_name("activate_tab_0").is_none());
        assert!(action_by_name("bogus").is_none());
        // Removed actions are unknown names now (user bindings to them are
        // logged and ignored).
        for removed in ["swallow", "tmux_detach", "tmux_new_session"] {
            assert!(action_by_name(removed).is_none(), "{removed}");
        }
        assert!(action_names().all(|n| !n.starts_with("tmux_")));
        assert_eq!(
            action_by_name("activate_tab_2").unwrap().as_any().downcast_ref::<ActivateTab>(),
            Some(&ActivateTab(TabTarget::Nth(1)))
        );
    }

    #[test]
    fn palette_labels_are_unique_and_resolve() {
        let mut seen = std::collections::HashSet::new();
        for (name, label, build) in ACTIONS {
            let Some(label) = label else { continue };
            assert!(seen.insert(*label), "duplicate label {label:?}");
            let action = action_by_name(name).unwrap_or_else(|| panic!("{name} does not resolve"));
            assert!(action.partial_eq(&*build()), "{name}");
        }
        assert!(palette_commands().iter().all(|(_, a)| !a.partial_eq(&OpenCommandPalette) && !a.partial_eq(&NoAction)));
    }

    /// The tab and zone menus' hidden openers resolve by name and stay out
    /// of the palette; the menus' items take their labels from the table.
    #[test]
    fn menu_openers_are_hidden_and_menu_labels_come_from_the_table() {
        for (name, action) in [("open_tab_menu", &OpenTabMenu as &dyn Action), ("open_zone_menu", &OpenZoneMenu)] {
            assert!(action_by_name(name).is_some_and(|a| a.partial_eq(action)), "{name}");
            assert!(action_names().any(|n| n == name), "{name} isn't listed");
            assert!(palette_commands().iter().all(|(_, a)| !a.partial_eq(action)), "{name} is in the palette");
            assert_eq!(menu_label(action), None, "{name}");
        }
        assert_eq!(menu_label(&RenameTab), Some("Rename Tab"));
        assert_eq!(menu_label(&SplitTerminalDown), Some("Split Terminal Down"));

        let menu = ActionMenu::new(
            vec![ActionRow::item(RenameTab, true), ActionRow::Separator, ActionRow::item(CloseTab, false)],
            &[Some("ctrl-shift-r".into()), None, None],
        );
        let labels: Vec<Option<&str>> = menu.entries.iter().map(|e| e.label()).collect();
        assert_eq!(labels, [Some("Rename Tab"), None, Some("Close Tab")]);
        assert_eq!(menu.entries[0].item().and_then(|i| i.shortcut.clone()), Some("ctrl-shift-r".into()));
        assert!(menu.entries[2].item().is_some_and(|i| i.disabled && i.shortcut.is_none()));
        assert!(menu.action(0).is_some_and(|a| a.partial_eq(&RenameTab)));
        // A separator and a disabled item run nothing.
        assert!(menu.action(1).is_none() && menu.action(2).is_none() && menu.action(3).is_none());
    }

    /// Items are keyed by their action's name, so a chosen key finds its
    /// action whatever its label or place; a disabled item's or an unknown
    /// key runs nothing. Shortcuts are taken as given, by row.
    #[test]
    fn action_menu_items_are_keyed_by_action_name() {
        let rows = vec![ActionRow::item(RenameTab, true), ActionRow::Separator, ActionRow::item(CloseTab, false)];
        let shortcuts: Vec<Option<SharedString>> = rows.iter().map(|row| row.action().map(|a| a.name().into())).collect();
        let menu = ActionMenu::new(rows, &shortcuts);
        let keys: Vec<Option<&str>> = menu.entries.iter().map(|e| e.key().map(|k| k.as_str())).collect();
        assert_eq!(keys, [Some(RenameTab.name()), None, Some(CloseTab.name())]);
        let shown: Vec<Option<SharedString>> = menu.entries.iter().map(|e| e.item().and_then(|i| i.shortcut.clone())).collect();
        assert_eq!(shown, shortcuts);
        assert!(menu.chosen(&RenameTab.name().into()).is_some_and(|a| a.partial_eq(&RenameTab)));
        assert!(menu.chosen(&CloseTab.name().into()).is_none(), "disabled");
        assert!(menu.chosen(&"Rename Tab".into()).is_none(), "a label isn't a key");
        // Fewer shortcuts than rows: the rest show none.
        let menu = ActionMenu::new(vec![ActionRow::item(RenameTab, true), ActionRow::item(CloseTab, true)], &[]);
        assert!(menu.entries.iter().all(|e| e.item().is_some_and(|i| i.shortcut.is_none())));
    }

    /// alt-1 to alt-8 go to the nth tab, alt-9 and `last_tab` to the last;
    /// `activate_tab_N` to the Nth.
    #[test]
    fn tab_keys_name_their_target() {
        let bindings = default_bindings();
        let target = |keys: &str| {
            bindings
                .iter()
                .filter(|b| b.keystrokes().iter().map(|k| k.unparse(host_os())).eq([keys.to_string()]))
                .find_map(|b| b.action().as_any().downcast_ref::<ActivateTab>().cloned())
        };
        for n in 1..=8 {
            assert_eq!(target(&format!("alt-{n}")), Some(ActivateTab(TabTarget::Nth(n - 1))), "alt-{n}");
        }
        assert_eq!(target("alt-9"), Some(ActivateTab(TabTarget::Last)));
        let built = |name: &str| action_by_name(name).and_then(|a| a.as_any().downcast_ref::<ActivateTab>().cloned());
        assert_eq!(built("last_tab"), Some(ActivateTab(TabTarget::Last)));
        assert_eq!(built("activate_tab_1"), Some(ActivateTab(TabTarget::Nth(0))));
        assert_eq!(built("activate_tab_12"), Some(ActivateTab(TabTarget::Nth(11))));
    }

    #[test]
    fn default_bindings_parse() {
        // KeyBinding::new panics on a keystroke it can't parse.
        let bindings = default_bindings();
        let settings = bindings.iter().filter(|b| b.action().partial_eq(&OpenSettings)).count();
        assert_eq!(settings, 2);
        let find: Vec<String> = bindings
            .iter()
            .filter(|b| b.action().name().starts_with("brindle::Find"))
            .map(|b| format!("{:?}", b.keystrokes()))
            .collect();
        assert_eq!(find.len(), 6, "{find:?}");
        assert!(action_by_name("find").is_some_and(|a| a.partial_eq(&Find)));
        assert!(action_by_name("find_toggle_regex").is_some_and(|a| a.partial_eq(&FindToggleRegex)));
    }

    #[test]
    fn settings_key_matches_what_gpui_reports() {
        // ctrl-shift-, on a US layout: xkb gives `<`, and GPUI drops shift
        // for symbols.
        let typed = gpui::Keystroke {
            modifiers: gpui::Modifiers { control: true, ..Default::default() },
            key: "<".into(),
            key_char: Some("<".into()),
        };
        let matched = default_bindings()
            .iter()
            .filter(|b| b.action().partial_eq(&OpenSettings))
            .map(|b| (format!("{:?}", b.keystrokes()), b.match_keystrokes(std::slice::from_ref(&typed))))
            .collect::<Vec<_>>();
        assert!(matched.iter().any(|(_, m)| *m == Some(false)), "{matched:#?}");
    }

    /// Real ctrl-shift-up/down presses (as GPUI reports them on Linux)
    /// resolve to the prompt jumps in a terminal, alone or in a zone tree;
    /// `--action` in the e2e cases skips the keymap, so this covers it.
    #[test]
    fn prompt_jump_keys_resolve_in_terminals() {
        use gpui::{KeyContext, Keymap, Keystroke, Modifiers};
        let keymap = Keymap::new(default_bindings());
        let press = |key: &str| Keystroke {
            modifiers: Modifiers { control: true, shift: true, ..Default::default() },
            key: key.into(),
            key_char: None,
        };
        let stacks = [vec!["Workspace", "Terminal"], vec!["Workspace", "ZoneTree", "Terminal"]];
        for stack in stacks {
            let contexts: Vec<KeyContext> = stack.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
            for (key, expected) in
                [("up", &JumpToPreviousPrompt as &dyn Action), ("down", &JumpToNextPrompt as &dyn Action)]
            {
                let (bindings, pending) = keymap.bindings_for_input(&[press(key)], &contexts);
                assert!(!pending, "{stack:?} {key}");
                let first = bindings.first().unwrap_or_else(|| panic!("{stack:?}: ctrl-shift-{key} is unbound"));
                assert!(first.action().partial_eq(expected), "{stack:?}: ctrl-shift-{key} -> {}", first.action().name());
            }
        }
    }

    #[test]
    fn zone_keys_resolve_in_zone_tree() {
        use gpui::{KeyContext, Keymap, Keystroke, Modifiers};
        let keymap = Keymap::new(default_bindings());
        let ctrl_shift = |key: &str| Keystroke {
            modifiers: Modifiers { control: true, shift: true, ..Default::default() },
            key: key.into(),
            key_char: None,
        };
        let alt = |key: &str| Keystroke {
            modifiers: Modifiers { alt: true, ..Default::default() },
            key: key.into(),
            key_char: None,
        };
        let ctrl_shift_alt = |key: &str| Keystroke {
            modifiers: Modifiers { control: true, shift: true, alt: true, ..Default::default() },
            key: key.into(),
            key_char: None,
        };
        let parse = |stack: &[&str]| -> Vec<KeyContext> { stack.iter().map(|c| KeyContext::parse(c).unwrap()).collect() };
        // A terminal zone, and an agent zone's prompt input (its text area
        // focused), which binds none of the zone's keys itself
        // (`zones-mixed-tabs`: ctrl-shift-e isn't a text area's select-to-end).
        let terminal = parse(&["Workspace", "ZoneTree", "Terminal"]);
        let prompt = parse(&["Workspace", "ZoneTree", "AgentZone", "Owner", "PromptInput", "TextArea"]);
        let keys = [
            (ctrl_shift("e"), &SplitTerminalRight as &dyn Action),
            (ctrl_shift("o"), &SplitTerminalDown as &dyn Action),
            (ctrl_shift_alt("e"), &SplitAgentRight as &dyn Action),
            (ctrl_shift_alt("o"), &SplitAgentDown as &dyn Action),
            (ctrl_shift("x"), &CloseZone as &dyn Action),
            (alt("left"), &FocusZoneLeft as &dyn Action),
            (alt("right"), &FocusZoneRight as &dyn Action),
            (alt("up"), &FocusZoneUp as &dyn Action),
            (alt("down"), &FocusZoneDown as &dyn Action),
        ];
        for (zone_ctx, (press, expected)) in [&terminal, &prompt].into_iter().flat_map(|c| keys.iter().map(move |k| (c, k))) {
            let (bindings, pending) = keymap.bindings_for_input(std::slice::from_ref(press), zone_ctx);
            assert!(!pending);
            let first = bindings[0].action();
            assert!(first.partial_eq(*expected), "{} in {zone_ctx:?}: {}", press.unparse(host_os()), first.name());
        }
    }

    /// The palette's commands are every labelled action in table order; the
    /// workspace keeps those available from the focused tab, in that order.
    #[test]
    fn palette_lists_only_available_actions() {
        use std::any::TypeId;
        let commands = palette_commands();
        let labelled: Vec<&str> = ACTIONS.iter().filter_map(|(_, label, _)| *label).collect();
        assert_eq!(commands.iter().map(|(l, _)| *l).collect::<Vec<_>>(), labelled);
        assert!(commands.iter().any(|(l, _)| *l == "Split Terminal Right"));
        assert!(commands.iter().all(|(l, _)| !l.starts_with("tmux") && !l.starts_with("Split Zone")));

        // As if focus were in a local terminal: workspace + terminal handlers,
        // a global listener, and ActivateTab (no_json) on the workspace.
        let available = [
            TypeId::of::<ActivateTab>(),
            TypeId::of::<ClearScrollback>(),
            TypeId::of::<ReloadConfig>(),
            TypeId::of::<OpenCommandPalette>(),
            TypeId::of::<NoAction>(),
        ];
        let labels: Vec<&str> = commands
            .into_iter()
            .filter(|(_, a)| available.contains(&a.as_any().type_id()))
            .map(|(l, _)| l)
            .collect();
        assert_eq!(labels, ["Go to Last Tab", "Clear Scrollback", "Reload Config"]);

        // The workspace registers Toggle Sidebar only while the active tab
        // has a sidebar, so the palette lists it exactly then.
        let with_sidebar = [available.as_slice(), &[TypeId::of::<ToggleSidebar>()]].concat();
        let labels: Vec<&str> = palette_commands()
            .into_iter()
            .filter(|(_, a)| with_sidebar.contains(&a.as_any().type_id()))
            .map(|(l, _)| l)
            .collect();
        assert!(labels.contains(&"Toggle Sidebar"), "{labels:?}");
        assert_eq!(labels.len(), 4);
    }

    /// The config can bind `toggle_sidebar`: no finding, and the key acts in
    /// the `Workspace` too, where the default does (design D18), so it works
    /// in the settings tab, the only tab with a sidebar.
    #[test]
    fn toggle_sidebar_is_bindable_from_the_config() {
        let (bindings, findings) = bound(&[("ctrl-alt-s", "toggle_sidebar")]);
        assert!(findings.is_empty(), "{findings:?}");
        assert!(bindings.iter().all(|binding| binding.action().partial_eq(&ToggleSidebar)), "{bindings:?}");
        assert_eq!(contexts(&bindings), ["Terminal", "Workspace"]);
    }

    /// Toggle Sidebar is a command of the window (`Workspace`) on ctrl-shift-b
    /// and of nothing nearer, so it acts from a terminal or an agent zone as
    /// from the settings tab; ctrl-b itself stays the shell's, and the
    /// action is bindable by name.
    #[test]
    fn toggle_sidebar_is_bound_in_the_workspace_alone() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let bindings = default_bindings();
        assert_eq!(bindings.iter().filter(|b| b.action().partial_eq(&ToggleSidebar)).count(), 1, "one binding");
        let keymap = Keymap::new(bindings);
        let press = |key: &str| Keystroke::parse_with_os(key, host_os()).unwrap();
        let first = |key: &str, stack: &[&str]| {
            let contexts: Vec<KeyContext> = stack.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
            let (bindings, _) = keymap.bindings_for_input(&[press(key)], &contexts);
            bindings.first().map(|b| b.action().name())
        };
        for stack in [
            &["Workspace"][..],
            &["Workspace", "ZoneTree", "Terminal"],
            &["Workspace", "ZoneTree", "AgentZone", "Owner", "PromptInput", "TextArea"],
            &["Workspace", "UiFocusScope", "SettingsDialog"],
            &["Workspace", "UiFocusScope", "SettingsDialog", "SettingsList"],
            &["Workspace", "UiFocusScope", "SettingsDialog", "TextInput"],
        ] {
            assert_eq!(first("ctrl-shift-b", stack), Some("brindle::ToggleSidebar"), "{stack:?}");
            assert_eq!(first("ctrl-b", stack), None, "{stack:?}: ctrl-b stays the terminal's");
        }
        // Only the Workspace context binds it: with it out of the stack, no
        // inner context's binding answers ctrl-shift-b.
        for stack in [&["ZoneTree", "Terminal"][..], &["SettingsDialog"], &["SettingsList"], &["TextInput"], &["AgentZone"]] {
            assert_eq!(first("ctrl-shift-b", stack), None, "{stack:?}");
        }
        assert!(action_by_name("toggle_sidebar").is_some_and(|a| a.partial_eq(&ToggleSidebar)));
        assert_eq!(menu_label(&ToggleSidebar), Some("Toggle Sidebar"));
    }

    /// The commands on the last command's line and output need a shell that
    /// marks its prompts, so the palette lists them only once the terminal has
    /// sent a prompt mark. The jump-to-prompt actions stay listed.
    #[test]
    fn the_last_command_actions_are_listed_only_after_a_prompt_mark() {
        let (without, with) = (
            PaletteFacts { prompt_marks: false, ..both_kinds(PaletteZone::Terminal) },
            PaletteFacts { prompt_marks: true, ..both_kinds(PaletteZone::Terminal) },
        );
        let listed = |facts| -> Vec<&'static str> {
            palette_commands().into_iter().filter(|(_, a)| palette_lists(&**a, facts)).map(|(l, _)| l).collect()
        };
        let hidden = [
            "Copy Last Command Line",
            "Select Last Command Output",
            "Copy Last Command Output",
            "Send Last Command Output to Agent",
        ];
        for label in hidden {
            assert!(!listed(without).contains(&label), "{label} without a prompt mark");
            assert!(listed(with).contains(&label), "{label} with one");
        }
        // Nothing else depends on it.
        let all = palette_commands().len();
        assert_eq!(listed(without).len(), all - hidden.len());
        assert_eq!(listed(with).len(), all);
        let jumps = palette_commands().into_iter().filter(|(_, a)| a.partial_eq(&JumpToPreviousPrompt) || a.partial_eq(&JumpToNextPrompt));
        for (label, action) in jumps {
            assert!(palette_lists(&*action, without), "{label} stays listed");
        }
    }

    /// In an agent zone the palette keeps the agent's, zone, tab and window
    /// commands and drops every command that acts on a terminal, the
    /// scrolling ones the agent view answers included.
    #[test]
    fn an_agent_zone_lists_no_terminal_commands() {
        let agent = both_kinds(PaletteZone::Agent);
        let listed: Vec<&str> =
            palette_commands().into_iter().filter(|(_, a)| palette_lists(&**a, agent)).map(|(l, _)| l).collect();
        for label in [
            "Stop Agent Turn",
            "Remove Queued Prompt",
            "Send Held Prompt Again",
            "Restart Agent and Continue",
            "Agent Conversations…",
            "Continue Agent Conversation…",
            "Copy Queued Prompt",
            "Copy Last Agent Message",
            "Copy Last Code Block",
            "Toggle Agent Thoughts",
            "Toggle Agent Steps",
            "Previous Tool Call",
            "Next Tool Call",
            "Scroll Agent to Bottom",
            "Split Agent Right",
            "Split Terminal Right",
            "Split Right With Profile…",
            "Close Zone",
            "New Tab",
            "Close Tab",
            "Quit",
        ] {
            assert!(listed.contains(&label), "{label} is listed");
        }
        for label in ["Clear Scrollback", "Find", "Paste", "Scroll to Bottom", "Scroll Page Up", "Jump to Next Prompt"] {
            assert!(!listed.contains(&label), "{label} isn't listed");
        }
        // Copy copies the conversation's selection (`agents-chat-selection`).
        assert!(listed.contains(&"Copy"), "Copy is listed");
    }

    /// The conversations commands (`agents-session-list` 5.1): in a shell
    /// Continue Agent Conversation… alone (Agent Conversations… is the agent
    /// zone's, so not available there); in an agent zone both, beside
    /// Restart Agent and Continue, which is there only while the zone's
    /// stopped agent can continue (`agents-resume-asks-directory`, 1.3);
    /// neither without an agent profile; no default keys.
    #[test]
    fn the_conversations_commands_are_listed_where_they_act() {
        use std::any::TypeId;
        let listed = |facts: PaletteFacts, available: &[TypeId]| -> Vec<&'static str> {
            palette_commands()
                .into_iter()
                .filter(|(_, a)| palette_lists(&**a, facts))
                .filter(|(_, a)| available.contains(&a.as_any().type_id()))
                .map(|(l, _)| l)
                .collect()
        };
        let workspace = [TypeId::of::<AgentContinueConversation>()];
        let agent_zone =
            [TypeId::of::<AgentContinueConversation>(), TypeId::of::<AgentConversations>(), TypeId::of::<AgentContinue>()];
        assert_eq!(listed(both_kinds(PaletteZone::Terminal), &workspace), ["Continue Agent Conversation…"]);
        assert_eq!(
            listed(both_kinds(PaletteZone::Agent), &agent_zone),
            ["Continue Agent Conversation…", "Restart Agent and Continue", "Agent Conversations…"]
        );
        let running = PaletteFacts { agent_continue: false, ..both_kinds(PaletteZone::Agent) };
        assert_eq!(
            listed(running, &agent_zone),
            ["Continue Agent Conversation…", "Agent Conversations…"],
            "Restart Agent and Continue only with something to continue"
        );
        let no_agent = PaletteFacts { agent_profiles: false, ..both_kinds(PaletteZone::Terminal) };
        assert!(listed(no_agent, &agent_zone).iter().all(|l| !l.contains("Agent Conversation")), "neither");
        let bindings = default_bindings();
        for action in [&AgentConversations as &dyn Action, &AgentContinueConversation] {
            assert!(bindings.iter().all(|b| !b.action().partial_eq(action)), "{} has no default key", action.name());
        }
    }

    /// ctrl-shift-d has no default binding anywhere, so it reaches the
    /// program in the terminal like any other unbound chord.
    #[test]
    fn ctrl_shift_d_is_unbound() {
        let d = gpui::Keystroke::parse("ctrl-shift-d").unwrap();
        assert!(default_bindings().iter().all(|b| b.match_keystrokes(std::slice::from_ref(&d)) != Some(false)));
    }

    /// On a select in the settings dialog the select's own keys win over
    /// the dialog's (up and down open it rather than move the dialog), and
    /// left and right reach nothing: a choice changes only through its menu.
    #[test]
    fn settings_select_keys_are_the_selects() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let contexts: Vec<KeyContext> = ["Workspace", "UiFocusScope", "SettingsDialog", "UiList"]
            .iter()
            .map(|c| KeyContext::parse(c).unwrap())
            .collect();
        let first = |key: &str| {
            let (bindings, pending) = keymap.bindings_for_input(&[Keystroke::parse_with_os(key, host_os()).unwrap()], &contexts);
            assert!(!pending, "{key}");
            bindings.first().map(|b| b.action().name())
        };
        assert_eq!(first("up"), Some("brindle_ui::ListUp"));
        assert_eq!(first("down"), Some("brindle_ui::ListDown"));
        assert_eq!(first("enter"), Some("brindle_ui::ListConfirm"));
        assert_eq!(first("home"), Some("brindle_ui::ListFirst"));
        assert_eq!(first("end"), Some("brindle_ui::ListLast"));
        assert_eq!(first("left"), None);
        assert_eq!(first("right"), None);
        assert_eq!(first("space"), None);
    }

    /// A question card's step keys (`agents-question-steps`, task 3.1):
    /// ctrl-pagedown and ctrl-pageup show the next and previous step while
    /// focus is in the card, and are the window's next and previous tab
    /// anywhere else in the zone; ctrl-tab and ctrl-shift-tab are the
    /// window's in both.
    #[test]
    fn a_question_cards_step_keys_shadow_the_tab_keys_only_inside_it() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let stack = |names: &[&str]| -> Vec<KeyContext> {
            names.iter().map(|c| KeyContext::parse(c).unwrap()).collect()
        };
        let first = |key: &str, contexts: &[KeyContext]| {
            let (bindings, _) = keymap.bindings_for_input(&[Keystroke::parse_with_os(key, host_os()).unwrap()], contexts);
            bindings.first().map(|b| b.action().name())
        };
        let card = stack(&["Workspace", "ZoneTree", "AgentZone", "Owner", "AgentQuestion"]);
        let zone = stack(&["Workspace", "ZoneTree", "AgentZone", "Owner", "PromptInput", "TextArea"]);
        assert_eq!(first("ctrl-pagedown", &card), Some("brindle::QuestionNextStep"));
        assert_eq!(first("ctrl-pageup", &card), Some("brindle::QuestionPrevStep"));
        assert_eq!(first("ctrl-pagedown", &zone), Some("brindle::NextTab"));
        assert_eq!(first("ctrl-pageup", &zone), Some("brindle::PrevTab"));
        for contexts in [&card, &zone] {
            assert_eq!(first("ctrl-tab", contexts), Some("brindle::NextTab"));
            assert_eq!(first("ctrl-shift-tab", contexts), Some("brindle::PrevTab"));
        }
        assert_eq!(first("escape", &card), Some("brindle::AgentCancel"), "escape is still the zone's, which the card answers");
    }

    /// A focused theme or profile list takes the list keys; elsewhere in
    /// the dialog (a footer button, say) up, down, home and end are unbound.
    #[test]
    fn settings_list_keys_are_the_lists() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let stack = |extra: &[&str]| -> Vec<KeyContext> {
            ["Workspace", "UiFocusScope", "SettingsDialog"]
                .iter()
                .chain(extra)
                .map(|c| KeyContext::parse(c).unwrap())
                .collect()
        };
        let first = |key: &str, contexts: &[KeyContext]| {
            let (bindings, _) = keymap.bindings_for_input(&[Keystroke::parse_with_os(key, host_os()).unwrap()], contexts);
            bindings.first().map(|b| b.action().name())
        };
        let list = stack(&["SettingsList"]);
        assert_eq!(first("up", &list), Some("brindle::SettingsUp"));
        assert_eq!(first("down", &list), Some("brindle::SettingsDown"));
        assert_eq!(first("ctrl-p", &list), Some("brindle::SettingsUp"));
        assert_eq!(first("ctrl-n", &list), Some("brindle::SettingsDown"));
        assert_eq!(first("home", &list), Some("brindle::SettingsFirst"));
        assert_eq!(first("end", &list), Some("brindle::SettingsLast"));
        assert_eq!(first("enter", &list), Some("brindle::SettingsConfirm"));
        let button = stack(&[]);
        for key in ["up", "down", "home", "end"] {
            assert_eq!(first(key, &button), None, "{key}");
        }
        // A section's button is a stop of its own with no key of the
        // dialog's on it (the old section list's up, down, home and end
        // went with it); the window's tab keys reach the window from every
        // stop of the dialog.
        for contexts in [&list, &button] {
            assert_eq!(first("ctrl-tab", contexts), Some("brindle::NextTab"));
            assert_eq!(first("ctrl-shift-tab", contexts), Some("brindle::PrevTab"));
            assert_eq!(first("ctrl-pagedown", contexts), Some("brindle::NextTab"));
            assert_eq!(first("ctrl-pageup", contexts), Some("brindle::PrevTab"));
        }
    }

    /// A palette's keys, as gpui resolves them with focus in a list's
    /// filter and in a prompt's input: each `picker_*` name stands for the
    /// action its key resolves to, so `--action picker_*` and a user's
    /// binding of one do what the key does.
    #[test]
    fn palette_keys_and_picker_aliases() {
        use gpui::{KeyContext, Keymap, Keystroke};
        let keymap = Keymap::new(default_bindings());
        let stack = |names: &[&str]| -> Vec<KeyContext> {
            ["Workspace", "UiLayer", "UiFocusScope", "Palette"]
                .iter()
                .chain(names)
                .map(|c| KeyContext::parse(c).unwrap())
                .collect()
        };
        let list = stack(&["UiCommand", "UiList", "TextInput"]);
        let prompt = stack(&["TextInput"]);
        let first = |key: &str, contexts: &[KeyContext]| -> Box<dyn Action> {
            let (bindings, pending) = keymap.bindings_for_input(&[Keystroke::parse_with_os(key, host_os()).unwrap()], contexts);
            assert!(!pending, "{key}");
            bindings.first().unwrap_or_else(|| panic!("{key} is unbound")).action().boxed_clone()
        };
        let alias = |name: &str| action_by_name(name).unwrap_or_else(|| panic!("{name} does not resolve"));
        for (key, name) in [
            ("up", "picker_up"),
            ("down", "picker_down"),
            ("ctrl-p", "picker_up"),
            ("ctrl-n", "picker_down"),
            ("enter", "picker_confirm"),
            ("escape", "picker_cancel"),
            ("ctrl-shift-delete", "picker_kill"),
        ] {
            let action = first(key, &list);
            assert!(action.partial_eq(&*alias(name)), "list: {key} -> {}, {name} -> {}", action.name(), alias(name).name());
        }
        assert!(alias("picker_up").partial_eq(&brindle_ui::ListUp));
        assert!(alias("picker_down").partial_eq(&brindle_ui::ListDown));
        assert!(alias("picker_confirm").partial_eq(&brindle_ui::ListConfirm));
        assert!(alias("picker_cancel").partial_eq(&brindle_ui::Dismiss));
        assert!(alias("picker_kill").partial_eq(&PickerKill));
        // Home and end edit the filter; tab stays in the palette.
        assert!(first("home", &list).partial_eq(&brindle_ui::TextInputHome));
        assert!(first("end", &list).partial_eq(&brindle_ui::TextInputEnd));
        assert!(first("tab", &list).partial_eq(&brindle_ui::FocusNext));
        assert!(first("shift-tab", &list).partial_eq(&brindle_ui::FocusPrev));
        // A prompt: enter submits and escape dismisses, by the same names.
        assert!(first("enter", &prompt).partial_eq(&*alias("picker_confirm")));
        assert!(first("escape", &prompt).partial_eq(&*alias("picker_cancel")));
        assert!(first("tab", &prompt).partial_eq(&brindle_ui::FocusNext));
    }

    /// Enter on a focused button in the dialog: its only binding is
    /// `SettingsConfirm`, whose handler propagates when a button has focus
    /// (`settings_dialog::enter_confirms`), so gpui goes on to the button's
    /// own key-down, which takes a bare enter. Nothing else in the stack
    /// binds enter, so nothing else runs.
    #[test]
    fn enter_on_a_dialog_button_reaches_the_button() {
        use gpui::{KeyContext, Keymap, Keystroke, Modifiers};
        let keymap = Keymap::new(default_bindings());
        let contexts: Vec<KeyContext> = ["Workspace", "UiFocusScope", "SettingsDialog"]
            .iter()
            .map(|c| KeyContext::parse(c).unwrap())
            .collect();
        let (bindings, pending) = keymap.bindings_for_input(&[Keystroke::parse("enter").unwrap()], &contexts);
        assert!(!pending);
        let names: Vec<_> = bindings.iter().map(|b| b.action().name()).collect();
        assert_eq!(names, ["brindle::SettingsConfirm"]);
        assert_eq!(
            brindle_ui::key_activation("enter", Modifiers::default(), false, &brindle_ui::ACTIVATION_KEYS),
            Some(gpui::KeyboardButton::Enter)
        );
    }
}
