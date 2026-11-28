//! Recording settings and status as the capture runtime reports them, the
//! labels derived from them (`recording-status-helpers.ts`,
//! `audio-device-selection.ts`), and saving settings
//! (`saveRecordingSettings`).

use std::cmp::Ordering;

use alloy_desktop::recording_host::RecordingSettings;
use alloy_recorder::types::{
    RecordingAudioDevice, RecordingAudioDeviceKind, RecordingAudioDeviceSelection,
    RecordingAudioMode, RecordingCaptureMode, RecordingGame, RecordingStatus,
};
use gpui_kit::*;
use serde::Deserialize;
use serde_json::Value;

use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::ui::toast;

/// The settings and status the runtime last reported; `None` until it has.
pub struct Snapshot {
    pub settings: Option<RecordingSettings>,
    pub status: Option<RecordingStatus>,
}

/// The dot on the rail item (`RecordingStatusIndicator`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Indicator {
    Active,
    Draining,
    Idle,
}

pub fn snapshot(cx: &App) -> Snapshot {
    fn parse<T: for<'de> Deserialize<'de>>(value: &Option<Value>) -> Option<T> {
        value.as_ref().and_then(|value| T::deserialize(value).ok())
    }
    let desktop = cx.global::<Desktop>();
    Snapshot {
        settings: parse(&desktop.settings),
        status: parse(&desktop.status),
    }
}

impl Snapshot {
    pub fn display_mode(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|settings| settings.capture_mode == RecordingCaptureMode::Display)
    }

    /// The detected game while capture is on.
    pub fn active_game(&self) -> Option<&RecordingGame> {
        self.settings
            .as_ref()
            .filter(|settings| settings.enabled)
            .and(self.status.as_ref())
            .and_then(|status| status.active_game_detail.as_ref())
    }

    /// `statusIndicator`.
    pub fn indicator(&self) -> Indicator {
        let (Some(settings), Some(status)) = (&self.settings, &self.status) else {
            return Indicator::Idle;
        };
        if !settings.enabled || !status.replay_active {
            Indicator::Idle
        } else if settings.capture_mode == RecordingCaptureMode::Game
            && status.active_game.is_none()
        {
            Indicator::Draining
        } else {
            Indicator::Active
        }
    }

    /// `statusLabel`.
    pub fn label(&self) -> SharedString {
        let Some(settings) = &self.settings else {
            return t("Loading capture");
        };
        let status = self.status.as_ref();
        if settings.capture_mode == RecordingCaptureMode::Display {
            return t("Display capture");
        }
        if !settings.enabled {
            return t("Capture off");
        }
        match status {
            Some(status) if status.replay_active && status.active_game.is_none() => {
                t("Replay buffer winding down")
            }
            _ => status
                .and_then(|status| status.active_game.clone())
                .map(SharedString::from)
                .unwrap_or_else(|| t("Waiting for game")),
        }
    }

    /// `captureTargetLabel`.
    pub fn target_label(&self) -> SharedString {
        let Some(settings) = &self.settings else {
            return t("Loading capture");
        };
        let status = self.status.as_ref();
        if settings.capture_mode == RecordingCaptureMode::Display {
            return status
                .and_then(|status| status.active_display.as_ref())
                .map(|display| SharedString::from(display.name.clone()))
                .unwrap_or_else(|| t("Display capture"));
        }
        match status.and_then(|status| status.active_game.as_ref()) {
            Some(game) => tf("{game} is being captured", &[("game", game)]),
            None => t("Alloy will start capturing when you launch a game."),
        }
    }

    pub fn applications_audio(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|settings| settings.audio_mode == RecordingAudioMode::Applications)
    }

    /// Every device the recorder lists or the settings select, sorted.
    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        merge_audio_devices(
            self.status
                .as_ref()
                .map(|status| status.available_audio_devices.as_slice())
                .unwrap_or_default(),
            self.settings
                .as_ref()
                .map(|settings| settings.audio_devices.as_slice())
                .unwrap_or_default(),
        )
    }
}

/// A device with its selection (`RecordingAudioDeviceView`).
#[derive(Clone)]
pub struct AudioDevice {
    pub selection: RecordingAudioDeviceSelection,
    /// Whether the recorder lists it now; a selected device may be unplugged.
    pub available: bool,
}

fn device_key(id: &str, kind: &RecordingAudioDeviceKind) -> (bool, String) {
    (*kind == RecordingAudioDeviceKind::Input, id.to_owned())
}

/// `mergeAudioDevices`: available devices with their selection, then the
/// selected ones that are missing.
fn merge_audio_devices(
    available: &[RecordingAudioDevice],
    selected: &[RecordingAudioDeviceSelection],
) -> Vec<AudioDevice> {
    let mut devices: Vec<AudioDevice> = Vec::new();
    for device in available {
        let key = device_key(&device.id, &device.kind);
        if devices
            .iter()
            .any(|known| device_key(&known.selection.id, &known.selection.kind) == key)
        {
            continue;
        }
        let selection = selected
            .iter()
            .find(|selection| device_key(&selection.id, &selection.kind) == key);
        devices.push(AudioDevice {
            selection: RecordingAudioDeviceSelection {
                id: device.id.clone(),
                label: device.label.clone(),
                kind: device.kind.clone(),
                enabled: selection.is_some_and(|selection| selection.enabled),
                volume: selection.map_or(100, |selection| selection.volume),
            },
            available: true,
        });
    }
    for selection in selected {
        let key = device_key(&selection.id, &selection.kind);
        if !devices
            .iter()
            .any(|known| device_key(&known.selection.id, &known.selection.kind) == key)
        {
            devices.push(AudioDevice {
                selection: selection.clone(),
                available: false,
            });
        }
    }
    devices.sort_by(|left, right| compare_devices(&left.selection, &right.selection));
    devices
}

/// Outputs before inputs, the default device first, then by label.
fn compare_devices(
    left: &RecordingAudioDeviceSelection,
    right: &RecordingAudioDeviceSelection,
) -> Ordering {
    let input =
        |device: &RecordingAudioDeviceSelection| device.kind == RecordingAudioDeviceKind::Input;
    input(left)
        .cmp(&input(right))
        .then_with(|| (right.id == "default").cmp(&(left.id == "default")))
        .then_with(|| left.label.to_lowercase().cmp(&right.label.to_lowercase()))
        .then_with(|| left.id.cmp(&right.id))
}

/// `toggleAudioDevice`: adds `device`, or replaces its entry while keeping
/// that entry's volume.
pub fn toggle_audio_device(
    current: &[RecordingAudioDeviceSelection],
    device: RecordingAudioDeviceSelection,
) -> Vec<RecordingAudioDeviceSelection> {
    let key = device_key(&device.id, &device.kind);
    let mut next = current.to_vec();
    match next
        .iter_mut()
        .find(|item| device_key(&item.id, &item.kind) == key)
    {
        Some(item) => {
            let volume = item.volume;
            *item = RecordingAudioDeviceSelection { volume, ..device };
        }
        None => next.push(device),
    }
    next
}

/// `audioDeviceMultiSelectLabel`.
pub fn audio_devices_label(selected: &[&AudioDevice], loaded: bool) -> SharedString {
    if !loaded {
        return t("Loading");
    }
    match selected {
        [] => t("Off"),
        [device] => device.selection.label.clone().into(),
        _ => tf("{count} selected", &[("count", &selected.len())]),
    }
}

#[derive(Default)]
struct SaveSequence(u64);

impl Global for SaveSequence {}

fn set_settings(settings: Value, cx: &mut App) {
    let desktop = cx.global_mut::<Desktop>();
    desktop.settings = Some(settings);
    desktop.revision += 1;
    cx.refresh_windows();
}

/// Shows `next` at once and saves it (`saveRecordingSettings`). A failed save
/// rolls back to what the runtime holds and says why, unless a newer save
/// replaced it meanwhile.
pub fn save(next: RecordingSettings, window: &mut Window, cx: &mut App) {
    let Ok(value) = serde_json::to_value(&next) else {
        return;
    };
    let sequence = {
        let saves = cx.default_global::<SaveSequence>();
        saves.0 += 1;
        saves.0
    };
    let previous = cx.global::<Desktop>().settings.clone();
    set_settings(value.clone(), cx);
    let saving = Desktop::invoke("recording.setSettings", vec![value], cx);
    window
        .spawn(cx, async move |cx| {
            let result = saving.await;
            let current = move |cx: &App| cx.global::<SaveSequence>().0 == sequence;
            let error = match result {
                Ok(saved) => {
                    cx.update(|_, cx| {
                        if current(cx) {
                            set_settings(saved, cx);
                        }
                    })
                    .ok();
                    return;
                }
                Err(error) => error,
            };
            let Ok(reading) = cx.update(|_, cx| {
                current(cx).then(|| Desktop::invoke("recording.getSettings", Vec::new(), cx))
            }) else {
                return;
            };
            let Some(reading) = reading else { return };
            let restored = reading.await.ok().or(previous);
            cx.update(|_, cx| {
                if !current(cx) {
                    return;
                }
                if let Some(restored) = restored {
                    set_settings(restored, cx);
                }
                log::warn!("Couldn't save recording settings: {error:#}");
                toast::error(
                    error_message(&error, "Couldn't save recording settings."),
                    cx,
                );
            })
            .ok();
        })
        .detach();
}

/// The runtime's message, translated, or `fallback` (`errorMessage`).
pub fn error_message(error: &anyhow::Error, fallback: &str) -> SharedString {
    let message = error.to_string();
    t(if message.is_empty() {
        fallback
    } else {
        &message
    })
}
