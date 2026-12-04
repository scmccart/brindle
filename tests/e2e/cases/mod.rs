//! The cases. Each is one function; `all` lists them in run order.
//!
//! Windows runs only its own cases (`win`), which include the `local-server-*`
//! ones: the others need X11.
#![cfg_attr(windows, allow(dead_code))]

mod agent;
mod agent_options;
mod agent_plans;
mod attach;
mod cards;
mod cli;
mod clipboard;
mod colors;
mod commands;
mod context;
mod conversations;
mod dump;
mod fonts;
mod images;
mod input;
mod instance;
mod launch;
mod links;
mod local_server;
mod mixed;
mod multi_window;
mod notify;
mod palette;
mod pointer;
mod profile_menu;
mod progress;
mod reload;
mod remote;
mod restore;
mod search;
mod settings;
mod shell;
mod status;
mod tab_menu;
mod tabs;
#[cfg(windows)]
mod win;
mod zone_menu;
mod zones;

use std::sync::{Arc, Mutex};

use crate::brindle::{Output, Run};
use crate::capture::{self, Cells, Changes, Image};
use crate::switches::TestSwitch;
use crate::{Case, Ctx, Result, ensure};

pub fn all() -> Vec<Case> {
    #[cfg(windows)]
    return win::all();
    #[cfg(not(windows))]
    unix()
}

fn unix() -> Vec<Case> {
    let (display, needing) = (Case::display, Case::needing);
    vec![
        Case::headless("cli-usage-errors", cli::usage_errors),
        Case::headless("cli-list-fault-switches", cli::list_fault_switches),
        display("dump-grid-geometry", dump::grid_geometry),
        display("dump-wait-for-timeout", dump::wait_for_timeout),
        display("dump-wait-for-pending", dump::wait_for_pending),
        display("dump-wait-for-clean", dump::wait_for_clean),
        display("remote-container-exec", remote::container_exec),
        display("remote-ssh-container", remote::ssh_container),
        display("remote-agent-ssh", remote::agent_ssh),
        display("remote-agent-login-terminal", remote::agent_login_terminal),
        display("remote-agent-attach", remote::agent_attach),
        display("remote-ssh-quit", remote::ssh_quit),
        display("remote-ssh-reattach-size", remote::ssh_reattach_size),
        display(
            "remote-ssh-reattach-background",
            remote::ssh_reattach_background,
        ),
        display("remote-ssh-split", remote::ssh_split),
        display("remote-mixed-tab", remote::mixed_tab),
        display("remote-ssh-network", remote::ssh_network),
        display(
            "remote-ssh-connect-at-launch",
            remote::ssh_connect_at_launch,
        ),
        display("remote-ssh-restored-closed", remote::ssh_restored_closed),
        display("remote-offline", remote::offline),
        display("remote-palette-slow-host", remote::palette_slow_host),
        display("colors-local", colors::local),
        display("colors-split-zone", colors::split_zone),
        display("colors-reload", colors::reload),
        display("colors-palette", colors::palette),
        display("colors-palette-reload", colors::palette_reload),
        display("settings-preview", settings::preview),
        display("settings-cancel", settings::cancel),
        display("settings-apply", settings::apply),
        display("settings-profile-preview", settings::profile_preview),
        display("settings-profile-save", settings::profile_save),
        display("settings-profile-rename", settings::profile_rename),
        display("settings-sections", settings::sections),
        display("settings-tab-wrap", settings::tab_wrap),
        display("settings-escape-menu", settings::escape_menu),
        display("settings-focus-rings", settings::focus_rings),
        display("settings-editor-select-ring", settings::editor_select_ring),
        display("settings-list-stop", settings::list_stop),
        display(
            "settings-editor-connect-at-launch",
            settings::editor_connect_at_launch,
        ),
        display("settings-enter-on-button", settings::enter_on_button),
        display("settings-close-button", settings::close_button),
        display("settings-builtin-theme", settings::builtin_theme),
        display("settings-section-shortcuts", settings::section_shortcuts),
        display("settings-section-list", settings::section_list),
        display("settings-themes-not-a-table", settings::themes_not_a_table),
        display("settings-fonts", fonts::settings_fonts),
        display("settings-clipboard", clipboard::settings_section),
        display("ui-font-config", fonts::ui_font_config),
        display("multi-process-local", multi_window::second_process_local),
        display("input-palette", input::palette),
        display("input-palette-run", input::palette_run),
        display("input-select-all", input::select_all),
        display("input-settings-tab", input::settings_tab),
        display("input-prompt-preselected", input::prompt_preselected),
        display("clipboard-right-click-paste", clipboard::right_click_paste),
        display("clipboard-right-click-off", clipboard::right_click_off),
        display(
            "clipboard-right-click-selection",
            clipboard::right_click_selection,
        ),
        display(
            "clipboard-right-click-mouse-mode",
            clipboard::right_click_mouse_mode,
        ),
        display(
            "clipboard-right-click-reload",
            clipboard::right_click_reload,
        ),
        display("clipboard-right-click-empty", clipboard::right_click_empty),
        display("clipboard-select-label", clipboard::select_label),
        display("clipboard-copy-to-app", clipboard::copy_to_app),
        display("clipboard-paste-from-app", clipboard::paste_from_app),
        display("clipboard-osc52-to-app", clipboard::osc52_to_app),
        display("clipboard-primary-both-ways", clipboard::primary_both_ways),
        display(
            "clipboard-image-pastes-nothing",
            clipboard::image_pastes_nothing,
        ),
        display(
            "clipboard-multiline-line-ends",
            clipboard::multiline_line_ends,
        ),
        display("links-local-click", links::local_click),
        display("links-mouse-mode", links::mouse_mode),
        display("links-opener-fails", links::opener_fails),
        display("links-refused", links::refused),
        display("links-notice-expires", links::notice_expires),
        display("links-notice-dismissed", links::notice_dismissed),
        Case::headless("launch-unknown-profile", launch::unknown_profile),
        display("profile-shortcut-missing", launch::shortcut_missing),
        display("restore-local-tabs", restore::local_tabs),
        display("restore-fallbacks", restore::fallbacks),
        display("restore-no-state-dir", restore::no_state_dir),
        display("restore-merge-windows", restore::merge_windows),
        display("restore-forget-on-exit", restore::forget_on_exit),
        display("restore-close-window", restore::close_window),
        display("restore-second-instance", restore::second_instance),
        display("tmux-legacy-config", restore::tmux_legacy_config),
        display("shell-prompt-jump", shell::prompt_jump),
        display("shell-no-marks-scroll-line", shell::no_marks_scroll_line),
        display("shell-failed-mark", shell::failed_mark),
        display("shell-select-output", shell::select_output),
        display("shell-clear-up-down", shell::clear_up_down),
        display("shell-633-marks", shell::marks_633),
        display("shell-633-copy-line", shell::copy_line_633),
        display("shell-633-cwd", shell::cwd_633),
        display("shell-633-palette", shell::palette_gating_633),
        display(
            "palette-output-hidden-without-integration",
            shell::palette_output_hidden_without_integration,
        ),
        display("shell-script-line-bash", shell::script_line_bash),
        display("shell-script-line-zsh", shell::script_line_zsh),
        display("shell-script-line-fish", shell::script_line_fish),
        display("notify-osc-local", notify::osc_local),
        display("notify-background-tab", notify::background_tab),
        display("notify-log-at-exit", notify::log_at_exit),
        display("notify-osc99-chunks", notify::osc99_chunks),
        display("notify-osc99-update", notify::osc99_update),
        display("notify-osc99-query", notify::osc99_query),
        display("notify-osc99-alive", notify::osc99_alive),
        display("notify-osc99-off", notify::osc99_off),
        display("notify-osc99-buttons", notify::osc99_buttons),
        display("notify-osc99-silent", notify::osc99_silent),
        display("status-local", status::local),
        display("status-background-tab", status::background_tab),
        display("progress-report", progress::report_split),
        display("progress-clears-at-prompt", progress::clears_at_prompt),
        display("progress-zones", progress::zones),
        display("progress-bar-colour", progress::bar_colour),
        display("context-badge", context::badge),
        display("context-run0-session", context::run0_session),
        display("context-end", context::end),
        display("context-zones", context::zones),
        display("pointer-query", pointer::query),
        display("pointer-current", pointer::current),
        display("pointer-dump", pointer::dump),
        display("pointer-drag", pointer::drag),
        display("search-local", search::local),
        display("search-step", search::step),
        display("search-long-query", search::long_query),
        display("search-input-selection", search::input_selection),
        display("search-invalid-regex", search::invalid_regex),
        display("search-close-restores", search::close_restores),
        display("search-zones", search::zones),
        display("palette-zone-action", palette::zone_action),
        display("palette-lists-for-tab", palette::lists_for_tab),
        display("palette-escape", palette::escape),
        display("palette-tab-stays", palette::tab_stays),
        display("palette-wrap", palette::wrap),
        display("palette-home-end", palette::home_end),
        display("palette-prompt-focus", palette::prompt_focus),
        display("palette-fits-window", palette::fits_window),
        display("commands-rename-tab", commands::rename_tab),
        display("reload-theme-attached", reload::theme_attached),
        display("reload-config-findings", reload::config_findings),
        display("reload-config-editor-local", reload::config_editor_local),
        display("zones-split-and-focus", zones::split_and_focus),
        display("zones-close", zones::close),
        display("zones-restore", zones::restore),
        display("zones-header-colors", zones::header_colors),
        display("zones-split-kinds", mixed::split_kinds).needs_fake_agent(),
        display("zones-split-ask", mixed::split_ask).needs_fake_agent(),
        display("zones-split-directory", mixed::split_directory).needs_fake_agent(),
        display("zones-mixed-restore", mixed::mixed_restore).needs_fake_agent(),
        display("zones-mixed-themes", mixed::mixed_themes).needs_fake_agent(),
        display("zones-login-no-split", mixed::login_no_split).needs_fake_agent(),
        display("zones-agent-beside-shell", mixed::agent_beside_shell).needs_fake_agent(),
        display("cards-zone-border", cards::zone_border),
        display("cards-zone-corners", cards::zone_corners),
        display("cards-zone-gap", cards::zone_gap),
        display("cards-zone-ring", cards::zone_ring),
        display("tabs-strip-colors", tabs::strip_colors),
        display("tabs-strip-keys", tabs::strip_keys),
        display("tabs-actions-keep-focus", tabs::actions_keep_focus),
        display("profile-menu-items", profile_menu::items),
        display("profile-menu-pick", profile_menu::pick),
        display("profile-menu-settings", profile_menu::settings),
        display(
            "profile-menu-palette-exclusive",
            profile_menu::palette_exclusive,
        ),
        display("tab-menu-items", tab_menu::items),
        display("tab-menu-choose", tab_menu::choose),
        display("tab-menu-exclusive", tab_menu::exclusive),
        display("zone-menu-items", zone_menu::items),
        display("zone-menu-choose", zone_menu::choose),
        display("zone-menu-too-small", zone_menu::too_small),
        display("local-server-session", local_server::session),
        display("local-server-close", local_server::close),
        display("local-server-quit", local_server::quit),
        display("local-server-crash", local_server::crash),
        display("local-server-close-zone", local_server::close_zone),
        display("local-server-close-window", local_server::close_window),
        display("local-server-close-command", local_server::close_command),
        display("local-server-reattach-quit", local_server::reattach_quit),
        display("local-server-633-attach", local_server::attach_633),
        display(
            "local-server-progress-attach",
            local_server::progress_attach,
        ),
        display("local-server-context-attach", local_server::context_attach),
        display("local-server-reattach-crash", local_server::reattach_crash),
        display(
            "local-server-reattach-killed",
            local_server::reattach_killed,
        ),
        display(
            "local-server-reattach-inactive",
            local_server::reattach_inactive,
        ),
        display(
            "local-server-reattach-closed-tab",
            local_server::reattach_closed_tab,
        ),
        display(
            "local-server-reattach-no-restore",
            local_server::reattach_no_restore,
        ),
        needing(
            "local-server-reattach-slow-listing",
            &[TestSwitch::LaunchListing],
            local_server::reattach_slow_listing,
        ),
        needing(
            "local-server-reattach-failed-listing",
            &[TestSwitch::LaunchListing],
            local_server::reattach_failed_listing,
        ),
        display(
            "local-server-reattach-second",
            local_server::reattach_second,
        ),
        display("local-server-layout", local_server::layout),
        display("local-server-layout-live", local_server::layout_live),
        display("local-server-palette", local_server::palette),
        display(
            "local-server-palette-highlight",
            local_server::palette_highlight,
        ),
        display(
            "local-server-palette-unlisted",
            local_server::palette_unlisted,
        ),
        display("local-server-attach-flag", local_server::attach_flag),
        display("instance-second-launch", instance::second_launch),
        display("instance-attach", instance::attach),
        display("instance-terminal-tab", instance::terminal_tab),
        display("instance-removed-option", instance::removed_option),
        display("instance-unknown-profile", instance::unknown_profile),
        display("local-server-env", local_server::env),
        display("local-server-core-restart", local_server::core_restart),
        display("local-server-replay-quiet", local_server::replay_quiet),
        display("local-server-holder-lost", local_server::holder_lost),
        display("local-server-reused-id", local_server::reused_id),
        needing(
            "local-server-sink-panic",
            &[TestSwitch::SinkPanic],
            local_server::sink_panic,
        ),
        needing(
            "local-server-session-error",
            &[TestSwitch::HolderPanic],
            local_server::session_error,
        ),
        // Unix only: the case makes the server directory unreadable with a mode.
        #[cfg(unix)]
        display("local-server-no-core-back", local_server::no_core_back),
        display("local-server-no-helper", local_server::no_helper),
        display("local-server-upgrade", local_server::upgrade),
        display("local-server-manage", local_server::manage),
        display("agent-first-prompt", agent::first_prompt).needs_fake_agent(),
        display("agent-launch-kinds", agent::launch_kinds).needs_fake_agent(),
        display("agent-handoff", agent::handoff).needs_fake_agent(),
        display("agent-turn", agent::turn).needs_fake_agent(),
        display("agent-prompt-stdin", agent::prompt_stdin).needs_fake_agent(),
        display("agent-seen", agent::seen).needs_fake_agent(),
        display("agent-palette-commands", agent::palette_commands).needs_fake_agent(),
        display("agent-close-confirm", agent::close_confirm).needs_fake_agent(),
        display("agent-close-idle", agent::close_idle).needs_fake_agent(),
        display("agent-multiline", agent::multiline).needs_fake_agent(),
        display("agent-cancel", agent::cancel).needs_fake_agent(),
        display("agent-permission-keys", agent::permission_keys).needs_fake_agent(),
        display("agent-permission-style", agent::permission_style).needs_fake_agent(),
        display("agent-working", agent::working).needs_fake_agent(),
        display("agent-tool-diff", agent::tool_diff).needs_fake_agent(),
        display("agent-tool-output", agent::tool_output).needs_fake_agent(),
        display("agent-client-terminal", agent::client_terminal).needs_fake_agent(),
        display("agent-client-terminal-off", agent::client_terminal_off).needs_fake_agent(),
        display("agent-tool-raw", agent::tool_raw).needs_fake_agent(),
        display("agent-tool-review", agent::tool_review).needs_fake_agent(),
        display("agent-tool-settings", agent::tool_settings).needs_fake_agent(),
        display("agent-tool-bounds", agent::tool_bounds).needs_fake_agent(),
        display("agent-tool-restore", agent::tool_restore).needs_fake_agent(),
        display("agent-tool-page", agent::tool_page).needs_fake_agent(),
        display("agent-tool-theme", agent::tool_theme).needs_fake_agent(),
        display("agent-permission-detail", agent::permission_detail).needs_fake_agent(),
        display("agent-thoughts", agent::thoughts).needs_fake_agent(),
        display("agent-scroll", agent::scroll).needs_fake_agent(),
        display("agent-earlier-page", agent::earlier_page).needs_fake_agent(),
        display("agent-earlier-scroll", agent::earlier_scroll).needs_fake_agent(),
        display("agent-earlier-reattach", agent::earlier_reattach).needs_fake_agent(),
        display("agent-copy", agent::copy).needs_fake_agent(),
        display("agent-markdown-render", agent::markdown_render).needs_fake_agent(),
        display("agent-markdown-stream", agent::markdown_stream).needs_fake_agent(),
        display("agent-markdown-copy", agent::markdown_copy).needs_fake_agent(),
        display("agent-markdown-links", agent::markdown_links).needs_fake_agent(),
        display("agent-markdown-layout", agent::markdown_layout).needs_fake_agent(),
        display("agent-markdown-long-table", agent::markdown_long_table).needs_fake_agent(),
        display("agent-zone-theme", agent::zone_theme).needs_fake_agent(),
        display("agent-split", agent::split).needs_fake_agent(),
        display("agent-no-command", agent::no_command).needs_fake_agent(),
        display("agent-first-prompt-login", agent::first_prompt_login).needs_fake_agent(),
        display("agent-login", agent::login).needs_fake_agent(),
        display("agent-login-methods", agent::login_methods).needs_fake_agent(),
        display("agent-login-fails", agent::login_fails).needs_fake_agent(),
        display("agent-login-cancel", agent::login_cancel).needs_fake_agent(),
        display("agent-login-prompt", agent::login_prompt).needs_fake_agent(),
        display(
            "agent-first-prompt-after-login",
            agent::first_prompt_after_login,
        )
        .needs_fake_agent(),
        display("agent-login-close", agent::login_close).needs_fake_agent(),
        display("agent-login-terminal", agent::login_terminal).needs_fake_agent(),
        display("agent-login-terminal-fails", agent::login_terminal_fails).needs_fake_agent(),
        display("agent-login-terminal-env", agent::login_terminal_env).needs_fake_agent(),
        display("agent-acp-version", agent::acp_version).needs_fake_agent(),
        display("agent-exit", agent::exit).needs_fake_agent(),
        display("agent-queue", agent::queue).needs_fake_agent(),
        display("agent-quit-restore", agent::quit_restore).needs_fake_agent(),
        display("agent-sweep", agent::sweep).needs_fake_agent(),
        display("agent-sessions-palette", agent::sessions_palette).needs_fake_agent(),
        display("agent-notify", agent::notify).needs_fake_agent(),
        display("agent-session-title", agent::session_title).needs_fake_agent(),
        display("agent-usage", agent::usage_note).needs_fake_agent(),
        display("agent-limits", agent::limits).needs_fake_agent(),
        display("agent-session-rename", agent::session_rename).needs_fake_agent(),
        // The agent profile is only listed: its agent never runs.
        display("agent-settings-profiles", agent::settings_profiles),
        needing("agent-broken", &[TestSwitch::SinkPanic], agent::broken).needs_fake_agent(),
        needing(
            "agent-first-prompt-before-the-session-runs",
            &[TestSwitch::SessionStartDelay],
            agent::first_prompt_before_the_session_runs,
        )
        .needs_fake_agent(),
        needing(
            "agent-prompt-before-the-attached-session-runs",
            &[TestSwitch::SessionStartDelay],
            agent::prompt_before_the_attached_session_runs,
        )
        .needs_fake_agent(),
        display("agent-continue-resume", agent::continue_resume).needs_fake_agent(),
        display("agent-continue-load", agent::continue_load).needs_fake_agent(),
        display("agent-continue-held", agent::continue_held).needs_fake_agent(),
        display("agent-continue-palette", agent::continue_palette).needs_fake_agent(),
        display("agent-continue-holder-lost", agent::continue_holder_lost).needs_fake_agent(),
        display("agent-continue-lost", agent::continue_lost).needs_fake_agent(),
        display("agent-continue-none", agent::continue_none).needs_fake_agent(),
        display("agent-continue-profile-gone", agent::continue_profile_gone).needs_fake_agent(),
        display("agent-continue-refused", agent::continue_refused).needs_fake_agent(),
        display("agent-continue-not-restored", agent::continue_not_restored).needs_fake_agent(),
        display("agent-conversations-list", conversations::list).needs_fake_agent(),
        display("agent-conversations-open", conversations::open).needs_fake_agent(),
        display("agent-conversations-stopped", conversations::stopped).needs_fake_agent(),
        display(
            "agent-command-completion",
            agent_options::command_completion,
        )
        .needs_fake_agent(),
        display("agent-option-command", agent_options::option_command).needs_fake_agent(),
        display("agent-option-set", agent_options::option_set).needs_fake_agent(),
        display("agent-option-modes", agent_options::option_modes).needs_fake_agent(),
        display("agent-option-refused", agent_options::option_refused).needs_fake_agent(),
        display("agent-option-restore", agent_options::option_restore).needs_fake_agent(),
        display("agent-option-continue", agent_options::option_continue).needs_fake_agent(),
        display("agent-option-set-back", agent_options::option_set_back).needs_fake_agent(),
        display("agent-option-defaults", agent_options::option_defaults).needs_fake_agent(),
        display(
            "agent-option-defaults-refused",
            agent_options::option_defaults_refused,
        )
        .needs_fake_agent(),
        display("agent-plan-progress", agent_plans::progress).needs_fake_agent(),
        display("agent-plan-markdown", agent_plans::markdown).needs_fake_agent(),
        display("agent-plan-dismiss", agent_plans::dismiss).needs_fake_agent(),
        display("agent-plan-restore", agent_plans::restore).needs_fake_agent(),
        display("agent-plan-settings", agent_plans::settings).needs_fake_agent(),
        display("agent-conversations-cli", conversations::cli).needs_fake_agent(),
        display("agent-conversations-failures", conversations::failures).needs_fake_agent(),
        display("terminal-to-agent-output", attach::output).needs_fake_agent(),
        display("terminal-to-agent-choose", attach::choose).needs_fake_agent(),
        display("terminal-to-agent-nothing", attach::nothing).needs_fake_agent(),
        display("agent-attach-file", attach::file).needs_fake_agent(),
        display("agent-file-mention", attach::mention).needs_fake_agent(),
        display("agent-attach-bounds", attach::bounds).needs_fake_agent(),
        display("agent-attach-queue", attach::queue).needs_fake_agent(),
        display("agent-attach-restore", attach::restore).needs_fake_agent(),
        display("agent-attach-settings", attach::settings).needs_fake_agent(),
        display("agent-image-attach", images::attach).needs_fake_agent(),
        display("agent-image-bounds", images::bounds).needs_fake_agent(),
        display("agent-image-queue", images::queue).needs_fake_agent(),
        display("agent-image-restore", images::restore).needs_fake_agent(),
        display("agent-text-large", images::text_large).needs_fake_agent(),
    ]
}

/// The clipboard cases' helpers (`--self-test`).
pub fn self_test_clipboard() -> Result {
    clipboard::self_test()
}

/// `agent-markdown-layout`'s and `agent-zone-theme`'s capture measures
/// (`--self-test`).
pub fn self_test_agent_layout() -> Result {
    agent::self_test_layout()?;
    agent::self_test_zone_theme()
}

/// The attachment cases' dump lines (`--self-test`).
pub fn self_test_attach() -> Result {
    attach::self_test()
}

/// The image cases' hash and generated files (`--self-test`).
pub fn self_test_images() -> Result {
    images::self_test()
}

/// The `agent-earlier-*` cases' long conversation script (`--self-test`).
pub fn self_test_agent_long_turn() -> Result {
    agent::self_test_long_turn()
}

/// The remote cases' parsers (`--self-test`).
pub fn self_test_remote() -> Result {
    remote::self_test()
}

/// The active terminal's cell grid, from the run's dump.
fn cells(out: &Output) -> Result<Cells> {
    Ok(Cells::from_pane(out.dump.grid()?, 0, 0))
}

/// A file in the case's directory that a command typed into a bash tab
/// waits for before it goes on, and that a later step's command creates:
/// what the first command does next happens only after that step, however
/// slowly the steps run.
struct Gate(std::path::PathBuf);

impl Gate {
    fn new(ctx: &Ctx, name: &str) -> Self {
        Gate(ctx.dir.join(name))
    }

    /// A bash command that returns once the file exists.
    fn wait(&self) -> String {
        format!("while [ ! -e '{}' ]; do sleep 0.1; done", self.0.display())
    }

    /// A command line, Enter included, that creates the file.
    fn open(&self) -> String {
        format!("touch '{}'\r", self.0.display())
    }
}

/// The gap round a local tab's zone cards (`ZONE_GAP`), and a card's border (`brindle_ui::CARD_BORDER`), in
/// logical pixels: a card's content starts this far in from the tab's area.
const ZONE_GAP: f32 = 6.0;
const CARD_BORDER: f32 = 1.0;
const CARD_INSET: f32 = ZONE_GAP + CARD_BORDER;

/// When step `step` (counted from 1) runs: Brindle runs its steps one
/// second apart, the first 1.5 s in.
fn step_time(step: usize) -> f64 {
    0.5 + step as f64
}

/// Window captures taken during a run, by name.
#[derive(Clone, Default)]
struct Shots(Arc<Mutex<Vec<(&'static str, Image)>>>);

impl Shots {
    /// Captures the window as `name` a little after step `step` ran, before
    /// the next one.
    fn after<'a>(&self, run: Run<'a>, ctx: &Ctx, step: usize, name: &'static str) -> Run<'a> {
        let (display, shots, slow) = (ctx.display.clone(), self.0.clone(), ctx.secs(1.0));
        run.call_at(step_time(step) + 0.55, move |pid| {
            let image = capture::grab(&display, pid, slow)?;
            shots.lock().unwrap().push((name, image));
            Ok(())
        })
    }

    /// Runs `check` on captures `a` and `b`, and saves both to the case
    /// directory when it fails.
    fn compare<T>(
        &self,
        ctx: &Ctx,
        (a, b): (&str, &str),
        check: impl FnOnce(&Image, &Image) -> Result<T>,
    ) -> Result<T> {
        let shots = self.0.lock().unwrap();
        let find = |name: &str| {
            shots
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, i)| i)
                .ok_or(format!("no capture {name:?}"))
        };
        let (first, second) = (find(a)?, find(b)?);
        let result = check(first, second);
        if result.is_err() {
            for (name, image) in [(a, first), (b, second)] {
                image
                    .save_ppm(&ctx.dir.join(format!("{name}.ppm")))
                    .map_err(|e| format!("{a} against {b}: saving {name}.ppm: {e}"))?;
            }
        }
        result.map_err(|e| format!("{a} against {b}: {e}"))
    }

    /// Captures `a` and `b` show the same view except for one focus ring:
    /// the pixels that differ form a band about 3 px wide around a box
    /// `width` by `height` logical pixels (ring included) within the given
    /// ranges. Both captures are saved to the case directory if not.
    fn expect_ring(
        &self,
        ctx: &Ctx,
        what: &str,
        pair: (&str, &str),
        scale: f32,
        width: (f32, f32),
        height: (f32, f32),
    ) -> Result<Changes> {
        self.compare(ctx, pair, |a, b| ring_between(a, b, scale, width, height))
            .map_err(|e| format!("{what} ({e})"))
    }
}

fn ring_between(
    a: &Image,
    b: &Image,
    scale: f32,
    width: (f32, f32),
    height: (f32, f32),
) -> Result<Changes> {
    let changes = a.changes(b, a.all(), 16)?;
    let (count, bbox) = (
        changes.count,
        changes.bbox.ok_or("no pixel differs: no ring")?,
    );
    let (w, h) = (
        (bbox.x1 - bbox.x0) as f32 / scale,
        (bbox.y1 - bbox.y0) as f32 / scale,
    );
    ensure!(
        (width.0..=width.1).contains(&w) && (height.0..=height.1).contains(&h),
        "the change spans {w}x{h} at {bbox:?}, want {width:?} x {height:?}"
    );
    // A 3 px ring (and a 1 px border inside it) along the box's edges, not
    // a filled box.
    let band = 2.0 * (w + h) * scale * 3.0 * scale;
    ensure!(
        (count as f32) >= band * 0.5 && (count as f32) <= band * 2.0,
        "{count} pixels differ in {w}x{h}, want a ring of about {band}"
    );
    Ok(changes)
}
