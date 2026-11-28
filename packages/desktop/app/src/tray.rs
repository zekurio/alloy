//! The tray icon (`tray.ts`). Left click shows the app, right click opens
//! the menu. Closing the window keeps Alloy running here; Quit from the menu
//! ends it.
//!
//! `tray-icon` draws it: a Win32 notification icon on Windows, and on Linux
//! a StatusNotifierItem over D-Bus (its `ksni` backend, without GTK).

use gpui_kit::*;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::t;
use crate::windows;

const SHOW: &str = "show";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";

/// Keeps the icon alive for as long as the app runs.
struct Tray(#[allow(dead_code)] TrayIcon);

impl Global for Tray {}

enum TrayAction {
    Show,
    Settings,
    Quit,
}

/// Adds the icon. A desktop without a tray still runs Alloy; it opens
/// from its launcher, which reaches the running app.
pub fn start(cx: &mut App) {
    if cx.has_global::<Tray>() {
        return;
    }
    match build() {
        Ok((tray, actions)) => {
            cx.set_global(Tray(tray));
            listen(actions, cx);
        }
        Err(error) => log::warn!("Could not add the tray icon: {error:#}"),
    }
}

fn build() -> anyhow::Result<(
    TrayIcon,
    futures::channel::mpsc::UnboundedReceiver<TrayAction>,
)> {
    let menu = Menu::new();
    menu.append_items(&[
        &MenuItem::with_id(SHOW, t("Show Alloy"), true, None),
        &MenuItem::with_id(SETTINGS, t("Settings"), true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(QUIT, t("Quit Alloy"), true, None),
    ])?;
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    // The handlers run on the tray's thread (the D-Bus service on Linux),
    // so they only queue the action for the app.
    let menu_sender = sender.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        let action = match event.id().0.as_str() {
            SHOW => TrayAction::Show,
            SETTINGS => TrayAction::Settings,
            QUIT => TrayAction::Quit,
            _ => return,
        };
        let _ = menu_sender.unbounded_send(action);
    })));
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = sender.unbounded_send(TrayAction::Show);
        }
    }));
    let tray = TrayIconBuilder::new()
        .with_id("alloy")
        .with_icon(icon()?)
        .with_tooltip("Alloy")
        .with_title("Alloy")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    Ok((tray, receiver))
}

/// The logo at tray size.
fn icon() -> anyhow::Result<Icon> {
    let png = crate::assets::AppAssets
        .load("tray-icon.png")?
        .ok_or_else(|| anyhow::anyhow!("The tray icon is not bundled."))?;
    let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)?.into_rgba8();
    let (width, height) = image.dimensions();
    Ok(Icon::from_rgba(image.into_raw(), width, height)?)
}

fn listen(mut actions: futures::channel::mpsc::UnboundedReceiver<TrayAction>, cx: &mut App) {
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while let Some(action) = actions.next().await {
            cx.update(|cx| match action {
                TrayAction::Show => windows::show_active(cx),
                TrayAction::Settings => windows::show_settings(cx),
                TrayAction::Quit => windows::request_quit(cx),
            });
        }
    })
    .detach();
}
