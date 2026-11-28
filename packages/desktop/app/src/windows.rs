//! The main window's lifecycle (`windows.ts`, `requestQuit` in `index.ts`).
//! Closing the window keeps Alloy running in the tray; the tray, a second
//! launch, or the app itself brings it back. Quitting stops the recorder
//! first.
//!
//! GPUI cannot hide a window, so closing destroys it and showing builds a
//! new one, which picks up the connection the app kept.

use gpui_kit::*;
use url::Url;

use crate::app::{AlloyApp, AppState, open_connection};
use crate::desktop::Desktop;
use crate::paths::APP_IDENTIFIER;
use crate::preferences::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, WindowState};
use crate::settings::{self, Section};
use crate::{images, runtime, ui};

#[derive(Default)]
struct Lifecycle {
    window: Option<AnyWindowHandle>,
    /// Set once a quit starts, so the tray and the window stop acting.
    quitting: bool,
    /// The recorder has stopped; the app may exit right away.
    stopped: bool,
}

impl Global for Lifecycle {}

/// Opens the main window, or focuses it when it is already open.
pub fn show_active(cx: &mut App) {
    if !focus_window(cx) {
        open_window(cx);
    }
}

/// Shows the window with settings at the desktop section (`showSettings`).
/// An open dialog, settings included, stays as it is.
pub fn show_settings(cx: &mut App) {
    show_active(cx);
    let Some(handle) = cx.default_global::<Lifecycle>().window else {
        return;
    };
    let _ = handle.update(cx, |_, window, cx| {
        // A new window shows its page on its first frame.
        window.defer(cx, |window, cx| {
            if AppState::get(cx).connection.is_some() && !ui::dialog::any_open(cx) {
                settings::open(Some(Section::Desktop), window, cx);
            }
        });
    });
}

fn focus_window(cx: &mut App) -> bool {
    let Some(handle) = cx.default_global::<Lifecycle>().window else {
        return false;
    };
    handle
        .update(cx, |_, window, _| window.activate_window())
        .is_ok()
}

/// Builds the window at its saved size. The root view restores the saved
/// server, or reuses the connection the app kept while it was in the tray.
pub fn open_window(cx: &mut App) {
    if cx.default_global::<Lifecycle>().quitting {
        return;
    }
    let saved = AppState::get(cx)
        .preferences
        .window_state()
        .unwrap_or(WindowState {
            width: 1280.,
            height: 800.,
            maximized: false,
        });
    let bounds = Bounds::centered(None, size(px(saved.width), px(saved.height)), cx);
    let options = WindowOptions {
        window_bounds: Some(if saved.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }),
        titlebar: Some(TitlebarOptions {
            title: Some("Alloy".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(APP_IDENTIFIER.to_owned()),
        focus: true,
        show: true,
        ..Default::default()
    };
    let result = gpui_kit::open_window(options, cx, |window, cx| {
        // Alt+F4 and the compositor's close behave like the close button.
        window.on_window_should_close(cx, |window, cx| {
            before_close(window, cx);
            true
        });
        cx.new(|cx| AlloyApp::new(window, cx))
    });
    match result {
        Ok((handle, _)) => cx.default_global::<Lifecycle>().window = Some(handle),
        Err(error) => log::error!("Could not open the window: {error:#}"),
    }
}

/// The window's close button: Alloy stays in the tray.
pub fn close_to_tray(window: &mut Window, cx: &mut App) {
    before_close(window, cx);
    window.remove_window();
}

fn before_close(window: &mut Window, cx: &mut App) {
    remember_window(window, cx);
    // Modals live app-wide; the next window starts without them.
    ui::dialog::close_all(window, cx);
    let lifecycle = cx.default_global::<Lifecycle>();
    if lifecycle.window == Some(window.window_handle()) {
        lifecycle.window = None;
    }
}

fn remember_window(window: &Window, cx: &App) {
    let maximized = window.is_maximized();
    let bounds = window.window_bounds().get_bounds();
    AppState::get(cx)
        .preferences
        .remember_window_state(WindowState {
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
            maximized,
        });
}

/// Connects to the saved server without a window, for a start in the tray,
/// so the capture library uploads to it before the window first opens.
pub fn restore_in_background(cx: &mut App) {
    let state = AppState::get(cx);
    let Some(url) = state.preferences.current_server() else {
        return;
    };
    let Some(session) = state.sessions.get(&url) else {
        return;
    };
    let sessions = state.sessions.clone();
    let attempt = runtime::io(async move {
        open_connection(&url, Some(session.token), sessions)
            .await
            .map_err(anyhow::Error::msg)
    });
    cx.spawn(async move |cx| {
        let connection = match attempt.await {
            Ok(connection) => connection,
            Err(error) => {
                log::warn!("Could not restore the saved server: {error:#}");
                return;
            }
        };
        cx.update(|cx| {
            // A window opened meanwhile restores the server itself.
            if cx.default_global::<Lifecycle>().window.is_some()
                || AppState::get(cx).connection.is_some()
            {
                return;
            }
            images::set_api(Some(connection.api.clone()), cx);
            Desktop::select_server(Some(connection.api.origin().clone()), cx);
            cx.global_mut::<AppState>().connection = Some(connection);
        });
    })
    .detach();
}

/// Stops the recorder and media work, then quits (`requestQuit`).
pub fn request_quit(cx: &mut App) {
    let lifecycle = cx.default_global::<Lifecycle>();
    if lifecycle.quitting {
        return;
    }
    lifecycle.quitting = true;
    if let Some(handle) = lifecycle.window {
        let _ = handle.update(cx, |_, window, cx| remember_window(window, cx));
    }
    let shutdown = Desktop::shutdown(cx);
    cx.spawn(async move |cx| {
        shutdown.await;
        cx.update(quit_stopped);
    })
    .detach();
}

/// Quits once the recorder has already stopped, as an update does before it
/// starts the installer.
pub fn quit_stopped(cx: &mut App) {
    let lifecycle = cx.default_global::<Lifecycle>();
    lifecycle.quitting = true;
    lifecycle.stopped = true;
    log::logger().flush();
    cx.quit();
}

/// Whether the recorder still has to stop when the app quits.
pub fn needs_shutdown(cx: &mut App) -> bool {
    !cx.default_global::<Lifecycle>().stopped
}

/// Hands a link the app will not open itself to the user's browser. Only
/// `http` and `https` without credentials go out, so a page cannot launch
/// another handler.
pub fn open_external(url: &str) {
    let Ok(parsed) = Url::parse(url) else {
        return;
    };
    let web = matches!(parsed.scheme(), "http" | "https");
    if !web || !parsed.username().is_empty() || parsed.password().is_some() {
        return;
    }
    if let Err(error) = open::that_detached(parsed.as_str()) {
        log::warn!("Could not open a link in the browser. {error}");
    }
}
