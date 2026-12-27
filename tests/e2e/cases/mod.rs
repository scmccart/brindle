//! The cases. Each is one function; `all` lists them in run order.
//!
//! Windows runs only its own cases (`win`), which include the `local-server-*`
//! ones: the others need X11.
#![cfg_attr(windows, allow(dead_code))]

#[cfg(windows)]
mod win;
mod agent;
mod agent_directory;
mod agent_exit;
mod agent_clear_rename;
mod agent_air_sessions;
mod agent_send_now;
mod agent_shared;
mod agent_start;
mod agent_options;
mod agent_plans;
mod agent_rules;
mod agent_send_files;
mod agent_background;
mod agent_settings;
mod attach;
mod base_env;
mod cards;
mod clipboard;
mod dump;
mod fonts;
mod icon;
mod images;
mod instance;
mod links;
mod local_server;
mod mixed;
mod multi_window;
mod restore;
mod notify;
mod palette;
mod pointer;
mod progress;
mod context;
mod remote;
mod reload;
mod renderer;
mod search;
mod secrets;
mod settings;
mod shell;
mod status;
mod tabs;
mod tray;
mod uninstall;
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
        display("dump-grid-geometry", dump::grid_geometry),
        display("renderer-gl-without-vulkan", renderer::gl_without_vulkan),
        display("fonts-none", fonts::none),
        display("fonts-lone-monospace", fonts::lone_monospace),
        display("dump-when-early", dump::dump_when_early),
        display("dump-when-after-steps", dump::dump_when_after_steps),
        display("dump-when-timeout", dump::dump_when_timeout),
        display("dump-when-pacing", dump::dump_when_pacing),
        display("dump-when-stale", dump::dump_when_stale),
        display("dump-wait-for-dump", dump::wait_for_dump),
        display("remote-container-exec", remote::container_exec),
        display("remote-named-profile", remote::named_profile),
        display("remote-ssh-container", remote::ssh_container),
        display("remote-ssh-home-directory", remote::ssh_home_directory),
        display("remote-ssh-terminal-directory-gone", remote::ssh_terminal_directory_gone),
        display("remote-agent-ssh", remote::agent_ssh),
        display("remote-agent-sends-files", remote::agent_send_files),
        display("remote-agent-directory", remote::agent_directory),
        display("remote-agent-split-asks", remote::agent_split_asks),
        display("remote-agent-login-terminal", remote::agent_login_terminal),
        display("remote-agent-attach", remote::agent_attach),
        display("remote-ssh-quit", remote::ssh_quit),
        display("remote-ssh-reattach-size", remote::ssh_reattach_size),
        display("remote-ssh-reattach-background", remote::ssh_reattach_background),
        display("remote-ssh-split", remote::ssh_split),
        display("remote-mixed-tab", remote::mixed_tab),
        display("remote-ssh-network", remote::ssh_network),
        display("remote-ssh-connect-at-launch", remote::ssh_connect_at_launch),
        display("remote-ssh-restored-closed", remote::ssh_restored_closed),
        display("remote-offline", remote::offline),
        display("remote-palette-slow-host", remote::palette_slow_host),
        needing("secrets-locked-restore", &[TestSwitch::SecretStore], secrets::locked_restore),
        needing("secrets-none-set", &[TestSwitch::SecretStore], secrets::none_set),
        needing("secrets-cli-hand-off", &[TestSwitch::SecretStore], secrets::cli_hand_off),
        needing("base-env-check-again", &[TestSwitch::BaseEnv], base_env::check_again),
        display("settings-focus-rings", settings::focus_rings),
        display("settings-editor-select-ring", settings::editor_select_ring),
        display("settings-section-list", settings::section_list),
        display("multi-process-local", multi_window::second_process_local),
        display("clipboard-copy-to-app", clipboard::copy_to_app),
        display("clipboard-paste-from-app", clipboard::paste_from_app),
        display("clipboard-osc52-to-app", clipboard::osc52_to_app),
        display("clipboard-primary-both-ways", clipboard::primary_both_ways),
        display("clipboard-image-pastes-nothing", clipboard::image_pastes_nothing),
        display("clipboard-multiline-line-ends", clipboard::multiline_line_ends),
        display("links-local-click", links::local_click),
        display("pointer-element", pointer::element),
        display("restore-local-tabs", restore::local_tabs),
        display("restore-no-state-dir", restore::no_state_dir),
        display("restore-forget-on-exit", restore::forget_on_exit),
        display("restore-close-window", restore::close_window),
        display("restore-second-instance", restore::second_instance),
        display("shell-failed-mark", shell::failed_mark),
        display("shell-script-line-bash", shell::script_line_bash),
        display("shell-script-line-zsh", shell::script_line_zsh),
        display("shell-script-line-fish", shell::script_line_fish),
        display("notify-log-at-exit", notify::log_at_exit),
        display("status-local", status::local),
        display("progress-zones", progress::zones),
        display("progress-bar-colour", progress::bar_colour),
        display("context-badge", context::badge),
        display("context-zones", context::zones),
        display("search-local", search::local),
        display("search-long-query", search::long_query),
        display("search-input-selection", search::input_selection),
        display("search-invalid-regex", search::invalid_regex),
        display("search-close-restores", search::close_restores),
        display("search-zones", search::zones),
        display("palette-fits-window", palette::fits_window),
        display("reload-theme-attached", reload::theme_attached),
        display("reload-config-findings", reload::config_findings),
        display("app-icon-follows-config", icon::follows_config),
        display("app-icon-not-installed", icon::not_installed),
        display("app-icon-preview", icon::preview),
        display("app-icon-shipped", icon::shipped_icon),
        display("zones-restore", zones::restore),
        display("zones-header-colors", zones::header_colors),
        display("zones-mixed-restore", mixed::mixed_restore).needs_fake_agent(),
        display("zones-mixed-themes", mixed::mixed_themes).needs_fake_agent(),
        display("cards-zone-border", cards::zone_border),
        display("cards-zone-corners", cards::zone_corners),
        display("cards-zone-gap", cards::zone_gap),
        display("cards-zone-ring", cards::zone_ring),
        display("tabs-strip-colors", tabs::strip_colors),
        display("local-server-close-window", local_server::close_window),
        display("local-server-reattach-quit", local_server::reattach_quit),
        display("local-server-633-attach", local_server::attach_633),
        display("local-server-progress-attach", local_server::progress_attach),
        display("local-server-context-attach", local_server::context_attach),
        display("local-server-reattach-crash", local_server::reattach_crash),
        display("local-server-reattach-killed", local_server::reattach_killed),
        display("local-server-reattach-inactive", local_server::reattach_inactive),
        display("local-server-reattach-closed-tab", local_server::reattach_closed_tab),
        display("local-server-reattach-no-restore", local_server::reattach_no_restore),
        needing("local-server-reattach-slow-listing", &[TestSwitch::LaunchListing], local_server::reattach_slow_listing),
        needing("local-server-reattach-failed-listing", &[TestSwitch::LaunchListing], local_server::reattach_failed_listing),
        display("local-server-reattach-second", local_server::reattach_second),
        display("local-server-layout", local_server::layout),
        display("local-server-palette", local_server::palette),
        display("local-server-attach-flag", local_server::attach_flag),
        display("instance-second-launch", instance::second_launch),
        display("instance-attach", instance::attach),
        display("instance-unknown-profile", instance::unknown_profile),
        // Unix only: the case makes the server directory unreadable with a mode.
        #[cfg(unix)]
        display("local-server-upgrade", local_server::upgrade),
        display("tray-quit-shows-sessions", tray::quit_shows_sessions),
        display("tray-relaunch-hides", tray::relaunch_hides),
        display("tray-agent-waiting", tray::agent_waiting).needs_fake_agent(),
        display("tray-brindle-killed", tray::brindle_killed),
        display("tray-last-session-ends", tray::last_session_ends),
        display("tray-server-stopped", tray::server_stopped),
        display("tray-core-restart", tray::core_restart),
        display("tray-off", tray::off),
        display("tray-turned-off-live", tray::turned_off_live),
        display("tray-one-process", tray::one_process),
        display("uninstall-stops-server", uninstall::stops_server),
        display("agent-first-prompt", agent::first_prompt).needs_fake_agent(),
        display("agent-handoff", agent::handoff).needs_fake_agent(),
        display("agent-prompt-stdin", agent::prompt_stdin).needs_fake_agent(),
        display("agent-seen", agent::seen).needs_fake_agent(),
        display("agent-permission-style", agent::permission_style).needs_fake_agent(),
        display("agent-ai-elements", agent::ai_elements).needs_fake_agent(),
        display("agent-code-highlight", agent::code_highlight).needs_fake_agent(),
        display("agent-relayed", agent::relayed).needs_fake_agent(),
        display("agent-steps", agent::steps).needs_fake_agent(),
        display("agent-citation", agent::citation).needs_fake_agent(),
        display("agent-tool-diff", agent::tool_diff).needs_fake_agent(),
        display("agent-tool-theme", agent::tool_theme).needs_fake_agent(),
        display("agent-earlier-scroll", agent::earlier_scroll).needs_fake_agent(),
        display("agent-markdown-layout", agent::markdown_layout).needs_fake_agent(),
        display("agent-zone-theme", agent::zone_theme).needs_fake_agent(),
        display("agent-quit-restore", agent::quit_restore).needs_fake_agent(),
        display("agent-sweep", agent::sweep).needs_fake_agent(),
        display("agent-sessions-palette", agent::sessions_palette).needs_fake_agent(),
        display("agent-notify", agent::notify).needs_fake_agent(),
        display("agent-quota-status", agent::quota_status).needs_fake_agent(),
        display("agent-git-status", agent::git_status).needs_fake_agent(),
        // The agent profile is only listed: its agent never runs.
        display("agent-continue-not-restored", agent::continue_not_restored).needs_fake_agent(),
        display("agent-plan-dismiss", agent_plans::dismiss).needs_fake_agent(),
        display("agent-send-files", agent_send_files::local).needs_fake_agent(),
        display("agent-send-pictures", agent_send_files::pictures).needs_fake_agent(),
        display("agent-subagent-open", agent_background::subagent_open).needs_fake_agent(),
        display("agent-subagent-spawn-line", agent_background::subagent_spawn_line).needs_fake_agent(),
        display("agent-subagent-attention", agent_background::subagent_attention).needs_fake_agent(),
        display("agent-subagent-ask-main", agent_background::subagent_ask_main).needs_fake_agent(),
        display("agent-background-task-stop", agent_background::background_task_stop).needs_fake_agent(),
        display("agent-notices-hidden", agent::notices_hidden).needs_fake_agent(),
        display("agent-pointer-copy", agent::pointer_copy).needs_fake_agent(),
        display("agent-select-copy", agent::select_copy).needs_fake_agent(),
        display("agent-pointer-links", agent::pointer_links).needs_fake_agent(),
        display("agent-pointer-turn", agent::pointer_turn).needs_fake_agent(),
        display("agent-question-answered", agent::question_answered).needs_fake_agent(),
        display("agent-question-withdrawn", agent::question_withdrawn).needs_fake_agent(),
        display("agent-settings-profile-new", agent_settings::new_profile).needs_fake_agent(),
        display("agent-settings-profile-zones", agent_settings::zones).needs_fake_agent(),
        display("agent-directory-palette", agent_directory::palette).needs_fake_agent(),
        display("agent-directory-typed", agent_directory::typed).needs_fake_agent(),
        display("agent-directory-escape", agent_directory::escape).needs_fake_agent(),
        display("agent-directory-cli", agent_directory::cli).needs_fake_agent(),
        display("agent-directory-recent-gone", agent_directory::recent_gone).needs_fake_agent(),
        display("terminal-asks-directory", agent_directory::terminal_asks),
        display("agent-type-while-starting", agent_start::type_while_starting).needs_fake_agent(),
        display("agent-start-stages", agent_start::start_stages).needs_fake_agent(),
        display("agent-option-flags", agent_options::option_flags).needs_fake_agent(),
        display("agent-option-memory", agent_options::option_memory).needs_fake_agent(),
        display("agent-option-restore-fresh", agent_options::option_restore_fresh).needs_fake_agent(),
        display("agent-exit-idle", agent_exit::idle).needs_fake_agent(),
        display("agent-exit-split", agent_exit::split).needs_fake_agent(),
        display("agent-exit-busy", agent_exit::busy).needs_fake_agent(),
        display("agent-exit-completion", agent_exit::completion).needs_fake_agent(),
        display("agent-clear-idle", agent_clear_rename::idle).needs_fake_agent(),
        display("agent-clear-busy", agent_clear_rename::busy).needs_fake_agent(),
        display("agent-clear-options", agent_clear_rename::options).needs_fake_agent(),
        display("agent-clear-restart", agent_clear_rename::restart).needs_fake_agent(),
        display("agent-clear-restart-fails", agent_clear_rename::restart_fails).needs_fake_agent(),
        display("agent-rename-title", agent_clear_rename::rename_title).needs_fake_agent(),
        display("agent-rename-command", agent_clear_rename::rename_command).needs_fake_agent(),
        display("agent-rename-none", agent_clear_rename::rename_none).needs_fake_agent(),
        display("agent-rewind", agent_air_sessions::rewind).needs_fake_agent(),
        display("agent-rewind-refused", agent_air_sessions::rewind_refused).needs_fake_agent(),
        display("agent-fork-message", agent_air_sessions::fork_message).needs_fake_agent(),
        display("agent-fork-whole", agent_air_sessions::fork_whole).needs_fake_agent(),
        display("agent-send-now-steer", agent_send_now::steer).needs_fake_agent(),
        display("agent-send-now-stop", agent_send_now::stops_then_sends).needs_fake_agent(),
        display("agent-permission-rules", agent_rules::permission_rules).needs_fake_agent(),
        display("agent-shared-process", agent_shared::shared_process).needs_fake_agent(),
        display("agent-conversations-archived", agent_air_sessions::conversations_archived).needs_fake_agent(),
        display("agent-conversations-archive-rename", agent_air_sessions::conversations_archive_rename).needs_fake_agent(),
        display("agent-attach-restore", attach::restore).needs_fake_agent(),
        display("agent-paste-attach", attach::paste_attach).needs_fake_agent(),
        display("agent-image-restore", images::restore).needs_fake_agent(),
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
/// waits for before it goes on, and that the case creates later: what the
/// command does next happens only after that, however slowly the steps
/// run.
struct Gate(std::path::PathBuf);

impl Gate {
    fn new(ctx: &Ctx, name: &str) -> Self {
        Gate(ctx.dir.join(name))
    }

    /// A bash command that returns once the file exists.
    fn wait(&self) -> String {
        format!("while [ ! -e '{}' ]; do sleep 0.1; done", self.0.display())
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
    fn compare<T>(&self, ctx: &Ctx, (a, b): (&str, &str), check: impl FnOnce(&Image, &Image) -> Result<T>) -> Result<T> {
        let shots = self.0.lock().unwrap();
        let find = |name: &str| shots.iter().find(|(n, _)| *n == name).map(|(_, i)| i).ok_or(format!("no capture {name:?}"));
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
        self.compare(ctx, pair, |a, b| ring_between(a, b, scale, width, height)).map_err(|e| format!("{what} ({e})"))
    }
}

fn ring_between(a: &Image, b: &Image, scale: f32, width: (f32, f32), height: (f32, f32)) -> Result<Changes> {
    let changes = a.changes(b, a.all(), 16)?;
    let (count, bbox) = (changes.count, changes.bbox.ok_or("no pixel differs: no ring")?);
    let (w, h) = ((bbox.x1 - bbox.x0) as f32 / scale, (bbox.y1 - bbox.y0) as f32 / scale);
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
