//! Launching Alloy at sign-in (`autostart.ts`, `DesktopAutostartSettings`).
//! The login item starts Alloy with `--autostart`, and such a start stays in
//! the tray.
//!
//! As in Electron, only installed Windows builds register one: the `Alloy`
//! value under `HKCU\…\CurrentVersion\Run`, which the NSIS uninstaller
//! removes by that name, with Task Manager's startup toggle under
//! `StartupApproved\Run`. A debug build would register itself, and Linux
//! autostart comes with its packages, so both report it as unsupported.

use std::io;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::t;
use crate::settings::panel::SettingRow;
use crate::theme::ActivePalette;
use crate::ui::controls::Switch;
use crate::ui::toast;
use crate::ui::{Button, TextScale};

/// The login item passes this.
pub const AUTOSTART_ARGUMENT: &str = "--autostart";

const UPDATE_FAILED: &str = "Couldn't update the startup setting.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutostartState {
    /// Whether this build can register a login item.
    pub supported: bool,
    /// Whether Alloy starts when the user signs in.
    pub enabled: bool,
}

pub fn get_state() -> io::Result<AutostartState> {
    platform::get_state()
}

/// Registers or removes the login item; it must read back as requested.
pub fn set_enabled(enabled: bool) -> io::Result<AutostartState> {
    let state = platform::set_enabled(enabled)?;
    if state.supported && state.enabled != enabled {
        return Err(io::Error::other(UPDATE_FAILED));
    }
    Ok(state)
}

#[cfg(all(windows, not(debug_assertions)))]
mod platform {
    use std::io;

    use windows_registry::{CURRENT_USER, Type};

    use super::{AUTOSTART_ARGUMENT, AutostartState};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Task Manager's per-entry startup toggle.
    const APPROVED_KEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    /// The uninstaller removes the value by this name (`nsis/installer.nsh`).
    const NAME: &str = "Alloy";
    /// HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND).
    const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;

    fn os<T>(result: windows_registry::Result<T>) -> io::Result<T> {
        result.map_err(|error| io::Error::other(error.message()))
    }

    /// Matched by value name, so a value whose quoting differs still reads
    /// as on. Task Manager marks a disabled entry with an odd first byte.
    pub fn get_state() -> io::Result<AutostartState> {
        let registered = CURRENT_USER
            .open(RUN_KEY)
            .and_then(|key| key.get_string(NAME))
            .is_ok();
        let approved = CURRENT_USER
            .open(APPROVED_KEY)
            .and_then(|key| key.get_value(NAME))
            .map_or(true, |value| value.first().is_none_or(|flag| flag & 1 == 0));
        Ok(AutostartState {
            supported: true,
            enabled: registered && approved,
        })
    }

    pub fn set_enabled(enabled: bool) -> io::Result<AutostartState> {
        let run = os(CURRENT_USER.create(RUN_KEY))?;
        if enabled {
            let executable = std::env::current_exe()?;
            let command = format!("\"{}\" {AUTOSTART_ARGUMENT}", executable.display());
            os(run.set_string(NAME, command))?;
            // Clears a disable from Task Manager, as Electron's `enabled` does.
            let approved = os(CURRENT_USER.create(APPROVED_KEY))?;
            let mut flags = [0_u8; 12];
            flags[0] = 2;
            os(approved.set_bytes(NAME, Type::Bytes, &flags))?;
        } else {
            match run.remove_value(NAME) {
                Err(error) if error.code().0 != NOT_FOUND => {
                    return Err(io::Error::other(error.message()));
                }
                _ => {}
            }
            if let Ok(approved) = CURRENT_USER.open(APPROVED_KEY) {
                let _ = approved.remove_value(NAME);
            }
        }
        get_state()
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
mod platform {
    use std::io;

    use super::AutostartState;

    const UNSUPPORTED: AutostartState = AutostartState {
        supported: false,
        enabled: false,
    };

    pub fn get_state() -> io::Result<AutostartState> {
        Ok(UNSUPPORTED)
    }

    pub fn set_enabled(_enabled: bool) -> io::Result<AutostartState> {
        Ok(UNSUPPORTED)
    }
}

/// The autostart row of Settings › Desktop › App, embedded by that panel.
pub fn settings_rows(_window: &mut Window, _cx: &mut App) -> AnyElement {
    AutostartRow.into_any_element()
}

/// The row's read (`useDesktopQuery`) and whether a toggle is saving. A
/// failed read stays in the row with a retry; a failed toggle is a toast.
#[derive(Default)]
struct RowState {
    state: Option<AutostartState>,
    started: bool,
    loading: bool,
    load_error: Option<SharedString>,
    pending: bool,
}

#[derive(IntoElement)]
struct AutostartRow;

fn load(row: &Entity<RowState>, cx: &mut App) {
    row.update(cx, |row, cx| {
        row.started = true;
        row.loading = true;
        cx.notify();
    });
    let read = cx.background_spawn(async { get_state() });
    let row = row.downgrade();
    cx.spawn(async move |cx| {
        let result = read.await;
        row.update(cx, |row, cx| {
            row.loading = false;
            match result {
                Ok(state) => {
                    row.state = Some(state);
                    row.load_error = None;
                }
                Err(error) => {
                    log::warn!("Couldn't load the startup setting: {error}");
                    row.load_error = Some(t("Couldn't load the startup setting."));
                }
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

fn toggle(row: &Entity<RowState>, enabled: bool, cx: &mut App) {
    row.update(cx, |row, cx| {
        row.pending = true;
        cx.notify();
    });
    let write = cx.background_spawn(async move { set_enabled(enabled) });
    let row = row.downgrade();
    cx.spawn(async move |cx| {
        let result = write.await;
        row.update(cx, |row, cx| {
            row.pending = false;
            match result {
                Ok(state) => row.state = Some(state),
                Err(error) => {
                    log::warn!("{UPDATE_FAILED} {error}");
                    toast::error(t(UPDATE_FAILED), cx);
                }
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

impl RenderOnce for AutostartRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let row = window.use_keyed_state("desktop-autostart", cx, |_, _| RowState::default());
        if !row.read(cx).started {
            load(&row, cx);
        }
        let p = cx.palette().clone();
        let current = row.read(cx);
        let (state, loading, load_error, pending) = (
            current.state,
            current.loading,
            current.load_error.clone(),
            current.pending,
        );
        let alert = load_error.clone().filter(|_| state.is_none() && !loading);
        let control = match state {
            None if load_error.is_some() && !loading => {
                let row = row.clone();
                Button::new("autostart-retry")
                    .outline()
                    .small()
                    .label(t("Try again"))
                    .on_click(move |_, _, cx| load(&row, cx))
                    .into_any_element()
            }
            None => skeleton(p.surface_raised).into_any_element(),
            Some(state) if state.supported => {
                let row = row.clone();
                Switch::new("autostart", state.enabled)
                    .disabled(pending)
                    .on_change(move |enabled, _, cx| toggle(&row, enabled, cx))
                    .into_any_element()
            }
            Some(_) => div()
                .flex_none()
                .fs_xs()
                .text_color(p.foreground_dim)
                .child(t("Unavailable in this build"))
                .into_any_element(),
        };
        // A failed read sits under the description, as in the web row.
        SettingRow::new(t("Start Alloy when you sign in"))
            .description(
                div()
                    .child(t(
                        "Launches in the background so your games are captured right away.",
                    ))
                    .when_some(alert, |this, alert| {
                        this.child(div().mt_1().text_color(p.danger).child(alert))
                    }),
            )
            .control(control)
    }
}

/// `Skeleton` sized like the switch.
fn skeleton(color: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .rounded_full()
        .bg(color)
        .with_animation(
            "autostart-skeleton",
            Animation::new(std::time::Duration::from_secs(2)).repeat(),
            // `animate-pulse`: down to half opacity halfway.
            |this, delta| this.opacity(1. - 0.5 * (1. - (2. * delta - 1.).abs())),
        )
}
