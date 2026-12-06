//! The desktop group's panels and the recording state they share
//! (`desktop-recording-context.tsx`, `desktop-recording-helpers.ts`).

pub mod app;
pub mod audio;
pub mod capture;
mod hotkey_input;
pub mod quality;

use std::collections::HashMap;

use alloy_host::recording_host::RecordingSettings;
use alloy_protocol::types::{RecordingBackendState, RecordingStatus};
use gpui_kit::*;
use serde::Deserialize;
use serde_json::Value;

use crate::desktop::Desktop;
use crate::i18n::{Locale, locale, t};
use crate::ui::controls::{Tone, callout};
use crate::ui::toast;

/// `RecordingErrorScope`: lists that report load failures, each in its own
/// slot so one failing neither clears nor shows up as another's error.
/// Failed actions report as toasts instead.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Sounds,
    Games,
}

/// `RecordingStorageInfo`: disk usage of the capture folder.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub output_folder: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub clips_bytes: u64,
}

/// `DesktopRecordingProvider`'s state: what the desktop panels share, so
/// switching between them keeps errors, storage info and in-flight saves.
#[derive(Default)]
pub struct Recording {
    errors: HashMap<Scope, String>,
    restarting: bool,
    storage: Option<StorageInfo>,
    storage_loading: bool,
    storage_error: Option<String>,
    /// Bumped per save so a stale answer never lands over a newer one.
    sequence: u64,
}

impl Global for Recording {}

impl Recording {
    fn update<R>(cx: &mut App, update: impl FnOnce(&mut Self) -> R) -> R {
        let result = update(cx.default_global::<Self>());
        cx.refresh_windows();
        result
    }

    pub fn error(scope: Scope, cx: &App) -> Option<String> {
        cx.try_global::<Self>()?.errors.get(&scope).cloned()
    }

    pub fn set_error(scope: Scope, message: Option<String>, cx: &mut App) {
        Self::update(cx, |state| match message {
            Some(message) => state.errors.insert(scope, message),
            None => state.errors.remove(&scope),
        });
    }

    pub fn restarting(cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|state| state.restarting)
    }

    pub fn storage(cx: &App) -> Option<StorageInfo> {
        cx.try_global::<Self>()?.storage.clone()
    }
}

/// The saved recording settings, once the runtime has them.
pub fn settings(cx: &App) -> Option<RecordingSettings> {
    let value = cx.try_global::<Desktop>()?.settings.clone()?;
    serde_json::from_value(value).ok()
}

pub fn status(cx: &App) -> Option<RecordingStatus> {
    let value = cx.try_global::<Desktop>()?.status.clone()?;
    serde_json::from_value(value).ok()
}

/// Controls stay disabled while the agent restarts or storage loads.
pub fn busy(cx: &App) -> bool {
    cx.try_global::<Recording>()
        .is_some_and(|state| state.restarting || state.storage_loading)
}

/// Why the panels can't load at all.
pub fn load_error(cx: &App) -> Option<String> {
    cx.try_global::<Desktop>()
        .and_then(|desktop| desktop.error.clone())
        .or_else(|| cx.try_global::<Recording>()?.storage_error.clone())
        .map(|error| message(&error, "Couldn't load recording settings."))
}

/// `errorMessage`: the failure's own text, else the fallback.
pub fn message(error: &str, fallback: &str) -> String {
    let error = error.trim();
    if error.is_empty() {
        t(fallback).to_string()
    } else {
        error.to_owned()
    }
}

fn set_settings(value: Option<Value>, cx: &mut App) {
    let desktop = cx.default_global::<Desktop>();
    desktop.settings = value;
    desktop.revision += 1;
    cx.refresh_windows();
}

/// `saveRecordingSettings`: applies `next` at once, then reconciles with the
/// host's answer. A rejected save rolls back to what the host holds.
pub fn save(next: RecordingSettings, cx: &mut App) {
    let Ok(value) = serde_json::to_value(&next) else {
        return;
    };
    let sequence = Recording::update(cx, |state| {
        state.sequence += 1;
        state.sequence
    });
    let previous = cx.try_global::<Desktop>().and_then(|d| d.settings.clone());
    set_settings(Some(value.clone()), cx);
    let request = Desktop::invoke("recording.setSettings", vec![value], cx);
    cx.spawn(async move |cx| {
        let result = request.await;
        let current = |cx: &mut AsyncApp| {
            cx.update(|cx| cx.try_global::<Recording>().map(|state| state.sequence))
                == Some(sequence)
        };
        if !current(cx) {
            return;
        }
        match result {
            Ok(saved) => cx.update(|cx| set_settings(Some(saved), cx)),
            Err(error) => {
                let restore = cx.update(|cx| Desktop::invoke("recording.getSettings", vec![], cx));
                let restored = restore.await.ok().or(previous);
                if current(cx) {
                    cx.update(|cx| {
                        set_settings(restored, cx);
                        toast::error(
                            message(&error.to_string(), "Couldn't save recording settings."),
                            cx,
                        );
                    });
                }
            }
        }
    })
    .detach();
}

/// Saves the settings with `change` applied to the latest saved values.
pub fn update(cx: &mut App, change: impl FnOnce(&mut RecordingSettings)) {
    if let Some(mut next) = settings(cx) {
        change(&mut next);
        save(next, cx);
    }
}

/// Restarts the capture sidecar and takes the status it reports. The
/// confirm dialog that runs it toasts a failure.
pub fn restart(cx: &mut App) -> Task<Result<(), String>> {
    Recording::update(cx, |state| state.restarting = true);
    let request = Desktop::invoke("recording.restartBackend", vec![], cx);
    cx.spawn(async move |cx| {
        let result = request.await;
        cx.update(|cx| {
            Recording::update(cx, |state| state.restarting = false);
            match result {
                Ok(status) => {
                    cx.default_global::<Desktop>().status = Some(status);
                    Ok(())
                }
                Err(error) => Err(message(&error.to_string(), "Couldn't restart Alloy agent.")),
            }
        })
    })
}

/// Loads the capture folder's disk usage, unless a load is running.
pub fn load_storage(cx: &mut App) {
    if Recording::update(cx, |state| {
        std::mem::replace(&mut state.storage_loading, true)
    }) {
        return;
    }
    let request = Desktop::invoke("recording.getStorageInfo", vec![], cx);
    cx.spawn(async move |cx| {
        let result = request
            .await
            .and_then(|value| Ok(serde_json::from_value(value)?));
        cx.update(|cx| {
            Recording::update(cx, |state| {
                state.storage_loading = false;
                match result {
                    Ok(info) => {
                        state.storage = Some(info);
                        state.storage_error = None;
                    }
                    Err(error) => state.storage_error = Some(error.to_string()),
                }
            })
        });
    })
    .detach();
}

/// `chooseOutputFolder`: the native folder picker; the host applies the
/// picked folder itself.
pub fn choose_output_folder(cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = picked.await else {
            return;
        };
        let Some(folder) = paths.into_iter().next() else {
            return;
        };
        let Some(runtime) = cx.update(|cx| Desktop::runtime(cx)) else {
            return;
        };
        let applied = crate::runtime::io(async move {
            runtime
                .set_output_folder(folder)
                .await
                .map_err(anyhow::Error::msg)
        })
        .await;
        match applied {
            Ok(_) => {
                let settings = cx.update(|cx| Desktop::invoke("recording.getSettings", vec![], cx));
                if let Ok(settings) = settings.await {
                    cx.update(|cx| set_settings(Some(settings), cx));
                }
                cx.update(|cx| {
                    cx.default_global::<Recording>().storage_loading = false;
                    load_storage(cx);
                });
            }
            Err(error) => cx.update(|cx| {
                toast::error(
                    message(&error.to_string(), "Couldn't change the capture folder."),
                    cx,
                )
            }),
        }
    })
    .detach();
}

/// `DesktopRecordingNotice`: the load failure, else the first failed list
/// load among `scopes`, else the capture status message.
pub fn notice(scopes: &[Scope], cx: &App) -> Option<AnyElement> {
    let error =
        load_error(cx).or_else(|| scopes.iter().find_map(|scope| Recording::error(*scope, cx)));
    let status = status(cx);
    let status_message = status
        .as_ref()
        .and_then(|status| status.message.as_deref())
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(t);
    let missing = status
        .as_ref()
        .is_some_and(|status| status.backend == RecordingBackendState::Missing);
    let tone = if error.is_none() && missing {
        Tone::Warning
    } else {
        Tone::Danger
    };
    let text: SharedString = error.map(Into::into).or(status_message)?;
    Some(
        callout(
            tone,
            Some("circle-alert"),
            div().line_clamp(3).child(text),
            cx,
        )
        .into_any_element(),
    )
}

/// `formatBytes`: decimal units, as disks are sold.
pub fn bytes(value: u64) -> String {
    let value = value as f64;
    let (scaled, digits, unit) = if value >= 1e12 {
        (value / 1e12, 2, "TB")
    } else if value >= 1e9 {
        (value / 1e9, 1, "GB")
    } else if value >= 1e6 {
        (value / 1e6, 0, "MB")
    } else if value >= 1e3 {
        (value / 1e3, 0, "KB")
    } else {
        return format!("{value} B");
    };
    let text = format!("{scaled:.digits$}");
    let text = if locale() == Locale::De {
        text.replace('.', ",")
    } else {
        text
    };
    format!("{text} {unit}")
}

/// `formatDuration`: "45s", "2m", "2m 30s".
pub fn duration(seconds: u32) -> String {
    if seconds < 60 {
        return format!("{seconds}s");
    }
    match seconds % 60 {
        0 => format!("{}m", seconds / 60),
        rest => format!("{}m {rest}s", seconds / 60),
    }
}
