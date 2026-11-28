//! Alloy's desktop app: a native GPUI client for an Alloy server, with the
//! recorder and capture library from the `alloy-desktop` host crate.

mod api;
mod app;
mod assets;
mod autostart;
mod components;
mod connect;
mod desktop;
mod format;
mod i18n;
mod images;
mod pages;
mod paths;
mod player;
mod preferences;
mod reactivate;
mod recording;
mod router;
mod runtime;
mod search;
mod session;
mod settings;
mod shell;
mod single_instance;
mod theme;
mod tray;
mod ui;
mod updater;
mod upload;
mod viewer;
mod windows;

use std::sync::Arc;

use alloy_desktop::runtime::CaptureAction;
use gpui_kit::*;

use crate::app::AppState;
use crate::desktop::Desktop;
use crate::paths::AppPaths;
use crate::preferences::Preferences;
use crate::session::SessionStore;
use crate::single_instance::{Instance, Request};

/// `--action clip` or `--action screenshot` (or `--action=clip`), which a
/// desktop shortcut or a script sends to the running app to save a capture
/// without a window. Only the first `--action` counts.
fn requested_action(args: &[String]) -> Option<CaptureAction> {
    let mut rest = args.iter().skip(1);
    while let Some(argument) = rest.next() {
        let value = if argument == "--action" {
            rest.next().map(String::as_str)
        } else if let Some(value) = argument.strip_prefix("--action=") {
            Some(value)
        } else {
            continue;
        };
        return value.and_then(CaptureAction::parse);
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let paths = AppPaths::resolve();
    let action = requested_action(&args);
    // A login item and a shortcut that found the app closed both leave it
    // in the tray, where the user opens it from.
    let starts_in_tray =
        args.iter().any(|arg| arg == autostart::AUTOSTART_ARGUMENT) || action.is_some();
    // Start tokio before GPUI, so host work can begin right away.
    runtime::handle();
    let request = action.map_or(Request::Show, Request::Action);
    let requests = match single_instance::claim(&paths.data, request) {
        Instance::Primary(requests) => requests,
        Instance::Forwarded => return,
    };
    if let Err(error) = alloy_desktop::logging::init(&paths.logs) {
        eprintln!("Could not open the log folder: {error}");
    }
    log::info!("Alloy desktop {} started", env!("CARGO_PKG_VERSION"));
    if let Some(action) = action {
        let action = match action {
            CaptureAction::Clip => "clip",
            CaptureAction::Screenshot => "screenshot",
        };
        log::warn!(
            "`--action {action}` found Alloy closed, so nothing was saved: there is no replay buffer yet. Alloy now runs in the tray for the next shortcut."
        );
    }
    let preferences = Arc::new(Preferences::new(&paths.data));
    let sessions = Arc::new(SessionStore::new(&paths.data));
    let locale = preferences
        .value::<String>("locale")
        .and_then(|code| i18n::Locale::from_code(&code))
        .unwrap_or_else(i18n::system_locale);
    i18n::set_locale(locale);

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        // Closing the last window keeps capture and media work alive in
        // the tray.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            assets::load_fonts(cx);
            theme::init(preferences.theme(), cx);
            theme::sync::restore(&preferences, cx);
            shell::bind_keys(cx);
            cx.set_global(AppState {
                paths: paths.clone(),
                preferences: preferences.clone(),
                sessions,
                connection: None,
            });
            Desktop::init(&paths, cx);
            cx.on_app_quit(|cx| {
                // Quitting from anywhere but the tray (the OS, a signal)
                // still stops the recorder, within GPUI's quit timeout.
                let shutdown = windows::needs_shutdown(cx).then(|| Desktop::shutdown(cx));
                async move {
                    if let Some(shutdown) = shutdown {
                        shutdown.await;
                    }
                }
            })
            .detach();
            listen_for_launches(requests, cx);
            tray::start(cx);
            updater::init(cx);
            // With a saved server the window restores it directly; a tray
            // start opens no window and connects in the background.
            if starts_in_tray {
                windows::restore_in_background(cx);
            } else {
                windows::open_window(cx);
            }
        });
}

/// A later launch: its capture runs without a window, anything else shows
/// the app.
fn listen_for_launches(
    mut requests: futures::channel::mpsc::UnboundedReceiver<Request>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while let Some(request) = requests.next().await {
            log::info!("Another launch asked for {request:?}");
            cx.update(|cx| match request {
                Request::Action(action) => Desktop::trigger(action, cx),
                Request::Show => windows::show_active(cx),
            });
        }
    })
    .detach();
}

/// The window's close button: Alloy stays in the tray.
pub fn close_window(window: &mut Window, cx: &mut App) {
    windows::close_to_tray(window, cx);
}
