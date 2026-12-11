//! The app icon follows the global theme (OpenSpec change
//! `themed-app-icon`). [`AppIconState`], a GPUI global made in `main`
//! before the first window, holds what the windows show and what the
//! launchers came to; it renders on the background executor and refreshes
//! the launchers on a thread of its own, so nothing is read, written or
//! rendered on the UI thread (`process R13`). What it decides is in
//! [`model`]; the platform work is `crate::desktop`'s.

pub mod model;

use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{App, BorrowAppContext as _, Global, Window};

use crate::desktop::{self, LauncherPlace};
use crate::theme::Theme;
use model::{AppIcon, Ladder, LauncherIcons, Latest, WindowIcon, WindowIconState};

/// The app icon's state: the windows' icon (a previewed theme's included)
/// and its rendered ladder, the render generations, and the config theme's
/// launcher refresh.
pub struct AppIconState {
    /// The icon the windows show.
    window_icon: AppIcon,
    /// What they got (the dump's `window=`).
    window: WindowIconState,
    /// The themed icon's rendered sizes, once its render returned.
    ladder: Option<Arc<Ladder>>,
    renders: Latest,
    /// The config theme's icon the launchers were last asked for.
    launcher_icon: Option<AppIcon>,
    /// What its refresh came to (the dump's `launcher=`).
    launcher: LauncherIcons,
    /// The `icon-launchers` thread's requests; `None` when it couldn't
    /// start.
    launchers: Option<std::sync::mpsc::Sender<AppIcon>>,
}

impl Global for AppIconState {}

impl AppIconState {
    /// Makes the global, with the shipped icon until a theme is applied,
    /// and starts the launcher thread for `place`.
    pub fn init(place: LauncherPlace, cx: &mut App) {
        let launchers = start_launchers(place, cx);
        cx.set_global(AppIconState {
            window_icon: AppIcon::Shipped,
            window: if desktop::WINDOW_ICONS { WindowIconState::Exe } else { WindowIconState::NotSet },
            ladder: None,
            renders: Latest::default(),
            launcher_icon: None,
            launcher: LauncherIcons::Pending,
            launchers,
        });
    }

    /// The windows take `theme`'s icon: the chrome's theme, a preview's
    /// included. Rendered off the UI thread; a render overtaken by a newer
    /// one is dropped.
    pub fn window_theme(theme: &Theme, cx: &mut App) {
        let icon = AppIcon::for_theme(theme);
        let Some(state) = cx.try_global::<AppIconState>() else { return };
        if state.window_icon == icon {
            return;
        }
        let generation = cx.update_global(|state: &mut AppIconState, _| {
            state.window_icon = icon;
            state.ladder = None;
            state.renders.next()
        });
        if !desktop::WINDOW_ICONS {
            return;
        }
        match icon {
            AppIcon::Shipped => {
                cx.update_global(|state: &mut AppIconState, _| state.window = WindowIconState::Exe);
                Self::apply_to_windows(cx);
            }
            AppIcon::Themed(_) => {
                cx.update_global(|state: &mut AppIconState, _| state.window = WindowIconState::Pending);
                let svg = model::svg(&icon).into_owned();
                let render = cx.background_executor().spawn(async move { model::ladder(&svg) });
                cx.spawn(async move |cx| {
                    let rendered = render.await;
                    cx.update(|cx| Self::rendered(generation, rendered, cx));
                })
                .detach();
            }
        }
    }

    /// A render returned: kept and applied when it is still the latest.
    fn rendered(generation: u64, rendered: Result<Ladder, model::RenderError>, cx: &mut App) {
        let Some(state) = cx.try_global::<AppIconState>() else { return };
        if !state.renders.is_current(generation) {
            return;
        }
        match rendered {
            Ok(ladder) => {
                cx.update_global(|state: &mut AppIconState, _| state.ladder = Some(Arc::new(ladder)));
                Self::apply_to_windows(cx);
            }
            Err(err) => {
                log::warn!("rendering the window icon: {err}");
                cx.update_global(|state: &mut AppIconState, _| state.window = WindowIconState::Failed);
            }
        }
    }

    /// What the windows are given now, or `None` while the themed icon
    /// renders.
    fn current(&self) -> Option<WindowIcon> {
        match (self.window_icon, &self.ladder) {
            (AppIcon::Shipped, _) => Some(WindowIcon::Shipped),
            (AppIcon::Themed(_), Some(ladder)) => Some(WindowIcon::Themed(ladder.clone())),
            (AppIcon::Themed(_), None) => None,
        }
    }

    /// Gives every open window the current icon.
    fn apply_to_windows(cx: &mut App) {
        let Some(icon) = cx.try_global::<AppIconState>().and_then(AppIconState::current) else { return };
        let mut outcome = None;
        for handle in cx.windows() {
            if let Ok(got) = handle.update(cx, |_, window, _| desktop::set_window_icon(window, &icon)) {
                outcome = Some(worse(outcome, got));
            }
        }
        if let Some(outcome) = outcome {
            cx.update_global(|state: &mut AppIconState, _| state.window = outcome);
        }
    }

    /// Gives `window` the current icon: a window that opened, or one whose
    /// scale changed (a move to another monitor), whose sizes change with
    /// it. One opened while the themed icon renders gets it when the
    /// render returns.
    pub fn apply_to(window: &mut Window, cx: &mut App) {
        if !desktop::WINDOW_ICONS {
            return;
        }
        let Some(icon) = cx.try_global::<AppIconState>().and_then(AppIconState::current) else { return };
        let got = desktop::set_window_icon(window, &icon);
        cx.update_global(|state: &mut AppIconState, _| state.window = got);
    }

    /// The launchers take `theme`'s icon: the config's global theme, never
    /// a preview. An unchanged icon asks for nothing.
    pub fn config_theme(theme: &Theme, cx: &mut App) {
        let icon = AppIcon::for_theme(theme);
        let Some(state) = cx.try_global::<AppIconState>() else { return };
        if state.launcher_icon == Some(icon) {
            return;
        }
        cx.update_global(|state: &mut AppIconState, _| {
            state.launcher_icon = Some(icon);
            state.launcher = LauncherIcons::Pending;
            let sent = state.launchers.as_ref().is_some_and(|launchers| launchers.send(icon).is_ok());
            if !sent {
                state.launcher = LauncherIcons::Failed("the launcher icon thread isn't running".into());
            }
        });
    }

    /// A refresh for `icon` came to `outcome`; kept when `icon` is still
    /// the one last asked for.
    fn refreshed(icon: AppIcon, outcome: LauncherIcons, cx: &mut App) {
        cx.update_global(|state: &mut AppIconState, _| {
            if state.launcher_icon == Some(icon) {
                state.launcher = outcome;
            }
        });
    }

    /// The window's icon, what the windows got and the launchers' outcome,
    /// for the dump; `None` without the global (a unit test's window).
    pub fn describe(cx: &App) -> Option<(AppIcon, WindowIconState, LauncherIcons)> {
        cx.try_global::<AppIconState>().map(|state| (state.window_icon, state.window, state.launcher.clone()))
    }
}

/// The dump's view of several windows: a failure shows over the rest.
fn worse(so_far: Option<WindowIconState>, got: WindowIconState) -> WindowIconState {
    match so_far {
        Some(WindowIconState::Failed) => WindowIconState::Failed,
        Some(_) | None => got,
    }
}

/// Starts the `icon-launchers` thread: it takes the latest icon asked for,
/// gathers the facts through the seam, plans, applies, and reports the
/// outcome to the UI thread. One refresh runs at a time; requests made
/// meanwhile collapse into the newest.
fn start_launchers(place: LauncherPlace, cx: &mut App) -> Option<std::sync::mpsc::Sender<AppIcon>> {
    let (requests, received) = std::sync::mpsc::channel::<AppIcon>();
    let (outcomes, mut done) = futures::channel::mpsc::unbounded::<(AppIcon, LauncherIcons)>();
    let started = std::thread::Builder::new().name("icon-launchers".into()).spawn(move || {
        while let Ok(mut icon) = received.recv() {
            while let Ok(newer) = received.try_recv() {
                icon = newer;
            }
            let outcome = refresh(&place, &icon);
            if outcomes.unbounded_send((icon, outcome)).is_err() {
                break;
            }
        }
    });
    if let Err(err) = started {
        log::warn!("could not start the launcher icon thread: {err}");
        return None;
    }
    cx.spawn(async move |cx| {
        while let Some((icon, outcome)) = done.next().await {
            cx.update(|cx| AppIconState::refreshed(icon, outcome, cx));
        }
    })
    .detach();
    Some(requests)
}

/// One launcher refresh: the facts, the plan, and for a write applying it.
/// Failures are logged with their path or step; they aren't the user's to
/// act on, so nothing shows in the window.
fn refresh(place: &LauncherPlace, icon: &AppIcon) -> LauncherIcons {
    let (facts, bytes) = match desktop::launcher_facts(place, icon) {
        Ok(found) => found,
        Err(why) => {
            log::warn!("reading the launcher icons: {why}");
            return LauncherIcons::Failed(why);
        }
    };
    let plan = model::launcher_plan(&facts);
    let applied = match &plan {
        model::LauncherPlan::Write { .. } => desktop::apply_launcher_plan(place, &plan, &bytes),
        model::LauncherPlan::Skip(_) | model::LauncherPlan::Unchanged => Ok(()),
    };
    if let Err(why) = &applied {
        log::warn!("updating the launcher icons: {why}");
    }
    model::launcher_outcome(&plan, applied)
}
