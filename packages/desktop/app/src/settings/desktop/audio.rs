//! Settings › Desktop › Audio (`DesktopAudioSettings`): the audio mode, the
//! device and application rows with their volume (`AudioRow`), live meters
//! (`desktop-audio-levels.tsx`), and `audio-device-selection.ts`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alloy_desktop::recording_host::RecordingSettings;
use alloy_recorder::types::{
    RecordingAudioApplicationSelection, RecordingAudioDeviceKind, RecordingAudioDeviceSelection,
    RecordingAudioLevel, RecordingAudioLevelTarget, RecordingAudioMode, RecordingStatus,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::capture::percent;
use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::settings::desktop as recording;
use crate::settings::panel::{
    HasPopups, Popups, Row, divided, icon_tile, loading, options, sections, select, subsection,
    subsection_with,
};
use crate::theme::ActivePalette;
use crate::ui::controls::{Checkbox, Slider, setting_rows};
use crate::ui::{Button, ButtonSize, TextScale, icon_sized, toast};

/// `RECORDING_MAX_AUDIO_SOURCES`: libobs has 64 channels and video takes one.
const MAX_SOURCES: usize = 63;
const MODES: [RecordingAudioMode; 2] = [
    RecordingAudioMode::Devices,
    RecordingAudioMode::Applications,
];
/// The host's level subscription expires, so it is renewed this often.
const HEARTBEAT: Duration = Duration::from_secs(4);
/// How long a transient's peak stays marked on the meter.
const PEAK_HOLD: Duration = Duration::from_millis(1500);

pub struct DesktopAudioPanel {
    popups: Popups,
    /// Volume sliders being dragged, by row key, saved once on release.
    volumes: HashMap<String, f32>,
    /// Each meter's held peak and when it was set.
    peaks: HashMap<String, (f32, Instant)>,
    _heartbeat: Task<()>,
}

impl HasPopups for DesktopAudioPanel {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl DesktopAudioPanel {
    /// `useAudioLevels`: asks for live levels while the panel is open.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let heartbeat = cx.spawn(async move |_, cx| {
            loop {
                let request =
                    cx.update(|cx| Desktop::invoke("recording.subscribeAudioLevels", vec![], cx));
                let _ = request.await;
                cx.background_executor().timer(HEARTBEAT).await;
            }
        });
        cx.on_release(|_, cx| {
            cx.default_global::<Desktop>().audio_levels = None;
            let stop = Desktop::invoke("recording.stopAudioLevels", vec![], cx);
            cx.spawn(async move |_| stop.await.ok()).detach();
        })
        .detach();
        Self {
            popups: Popups::default(),
            volumes: HashMap::new(),
            peaks: HashMap::new(),
            _heartbeat: heartbeat,
        }
    }

    /// The device groups (`AudioDeviceList`), all or only `kinds`.
    #[allow(clippy::too_many_arguments)]
    fn devices(
        &mut self,
        settings: &RecordingSettings,
        status: &RecordingStatus,
        levels: &Option<HashMap<String, f32>>,
        only_input: bool,
        busy: bool,
        limit: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = cx.palette().clone();
        let devices: Vec<DeviceView> = merge_devices(status, &settings.audio_devices)
            .into_iter()
            .filter(|device| {
                !only_input || device.selection.kind == RecordingAudioDeviceKind::Input
            })
            .collect();
        if devices.is_empty() {
            // In apps mode the input section is supplementary; stay quiet
            // when there are no microphones.
            if only_input {
                return Vec::new();
            }
            return vec![
                div()
                    .fs_xs()
                    .text_color(p.foreground_dim)
                    .child(t("No audio devices are available."))
                    .into_any_element(),
            ];
        }
        let mut groups = Vec::new();
        for (kind, title, glyph) in [
            (RecordingAudioDeviceKind::Output, t("Output"), "volume-2"),
            (RecordingAudioDeviceKind::Input, t("Input"), "mic"),
        ] {
            let rows: Vec<AnyElement> = devices
                .iter()
                .filter(|device| device.selection.kind == kind)
                .map(|device| {
                    let selection = device.selection.clone();
                    let key = format!("device:{}:{}", kind_id(&kind), selection.id);
                    let level = levels.as_ref().filter(|_| device.available).map(|levels| {
                        let id =
                            format!("device:{}:{}", kind_id(&kind), selection.id.to_lowercase());
                        levels.get(&id).copied().unwrap_or(0.)
                    });
                    let remove = (!device.available).then(|| {
                        let selection = selection.clone();
                        move |cx: &mut App| {
                            recording::update(cx, |next| {
                                next.audio_devices.retain(|item| {
                                    item.kind != selection.kind || item.id != selection.id
                                })
                            })
                        }
                    });
                    let save = move |enabled: Option<bool>, volume: Option<u32>, cx: &mut App| {
                        let mut device = selection.clone();
                        device.enabled = enabled.unwrap_or(device.enabled);
                        device.volume = volume.unwrap_or(device.volume);
                        recording::update(cx, |next| {
                            upsert_device(&mut next.audio_devices, device)
                        });
                    };
                    self.audio_row(
                        key,
                        icon_sized(glyph, 16., p.foreground_muted).into_any_element(),
                        device.selection.label.clone(),
                        Some(if device.available {
                            kind_label(&kind)
                        } else {
                            t("Unavailable")
                        }),
                        device.selection.enabled,
                        device.selection.volume,
                        device.available,
                        level,
                        busy,
                        limit,
                        remove,
                        save,
                        cx,
                    )
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            let heading = div()
                .flex()
                .items_center()
                .gap_2()
                .child(icon_sized(glyph, 16., p.foreground_muted))
                .child(title.clone());
            groups.push(
                subsection_with(title, heading.into_any_element(), None, None, cx)
                    .child(divided(rows, 12., cx))
                    .into_any_element(),
            );
        }
        groups
    }

    /// `AudioApplicationList`.
    fn applications(
        &mut self,
        settings: &RecordingSettings,
        status: &RecordingStatus,
        levels: &Option<HashMap<String, f32>>,
        busy: bool,
        limit: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let applications = merge_applications(
            &status.available_audio_applications,
            &settings.audio_applications,
        );
        let section = subsection(t("Applications"), None, None, cx);
        if applications.is_empty() {
            return section
                .child(
                    div()
                        .fs_xs()
                        .text_color(p.foreground_dim)
                        .child(t("Running applications outputting audio will appear here.")),
                )
                .into_any_element();
        }
        let rows: Vec<AnyElement> = applications
            .into_iter()
            .map(|application| {
                let level = levels.as_ref().map(|levels| {
                    levels
                        .get(&format!("application:{}", application.id))
                        .copied()
                        .unwrap_or(0.)
                });
                let subtitle = application
                    .executable
                    .clone()
                    .unwrap_or_else(|| application.window.clone());
                let (title, enabled, volume) = (
                    application.name.clone(),
                    application.enabled,
                    application.volume,
                );
                let key = format!("application:{}", application.id);
                let save = move |enabled: Option<bool>, volume: Option<u32>, cx: &mut App| {
                    let mut application = application.clone();
                    application.enabled = enabled.unwrap_or(application.enabled);
                    application.volume = volume.unwrap_or(application.volume);
                    recording::update(cx, |next| {
                        next.audio_applications
                            .retain(|item| item.id != application.id);
                        next.audio_applications.push(application);
                    });
                };
                // Icons arrive as data URLs, which the image cache doesn't load.
                self.audio_row(
                    key,
                    icon_sized("app-window", 16., p.foreground_muted).into_any_element(),
                    title,
                    Some(subtitle.into()),
                    enabled,
                    volume,
                    true,
                    level,
                    busy,
                    limit,
                    None::<fn(&mut App)>,
                    save,
                    cx,
                )
            })
            .collect();
        section.child(divided(rows, 12., cx)).into_any_element()
    }

    /// `AudioRow`: checkbox, icon, label, a volume slider, and the meter
    /// under it while live levels arrive.
    #[allow(clippy::too_many_arguments)]
    fn audio_row(
        &mut self,
        key: String,
        glyph: AnyElement,
        title: String,
        subtitle: Option<SharedString>,
        enabled: bool,
        volume: u32,
        available: bool,
        level: Option<f32>,
        busy: bool,
        limit: bool,
        remove: Option<impl Fn(&mut App) + 'static>,
        save: impl Fn(Option<bool>, Option<u32>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let volume = self.volumes.get(&key).copied().unwrap_or(volume as f32);
        let dim = !enabled || !available;
        let save = std::rc::Rc::new(save);
        let toggle = {
            let save = save.clone();
            move |checked: bool, _: &mut Window, cx: &mut App| {
                if checked && limit {
                    toast::error(
                        tf(
                            "You can capture up to {count} audio sources at once.",
                            &[("count", &MAX_SOURCES)],
                        ),
                        cx,
                    );
                    return;
                }
                save(Some(checked), None, cx);
            }
        };
        let toggle = std::rc::Rc::new(toggle);
        let can_toggle = !busy && (available || enabled);
        let change = cx.weak_entity();
        let commit = cx.weak_entity();
        let change_key = key.clone();
        let commit_key = key.clone();
        let meter = level.map(|level| self.meter(&key, level * volume / 100., enabled, cx));
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Checkbox::new(SharedString::from(format!("{key}-enabled")), enabled)
                            .disabled(!can_toggle)
                            .on_change({
                                let toggle = toggle.clone();
                                move |checked, window, cx| toggle(checked, window, cx)
                            }),
                    )
                    .child(icon_tile(28., glyph, cx).when(dim, |this| this.opacity(0.5)))
                    .child(
                        div()
                            .id(SharedString::from(format!("{key}-label")))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .when(dim, |this| this.opacity(0.5))
                            .when(can_toggle, |this| {
                                this.on_click(move |_, window, cx| toggle(!enabled, window, cx))
                            })
                            .child(div().truncate().fs_sm().medium().child(title))
                            .when_some(subtitle, |this, subtitle| {
                                this.child(
                                    div()
                                        .truncate()
                                        .fs_xs()
                                        .text_color(p.foreground_dim)
                                        .child(subtitle),
                                )
                            }),
                    )
                    .when_some(remove, |this, remove| {
                        this.child(
                            Button::new(SharedString::from(format!("{key}-remove")))
                                .ghost()
                                .size(ButtonSize::IconSm)
                                .icon("x")
                                .icon_size(16.)
                                .tooltip(t("Remove unavailable device"))
                                .disabled(busy)
                                .on_click(move |_, _, cx| remove(cx)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .w(px(208.))
                            .items_center()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Slider::new(
                                        SharedString::from(format!("{key}-volume")),
                                        volume,
                                    )
                                    .range(0., 100.)
                                    .disabled(busy || dim)
                                    .on_change(move |value, _, cx| {
                                        change
                                            .update(cx, |this, cx| {
                                                this.volumes.insert(change_key.clone(), value);
                                                cx.notify();
                                            })
                                            .ok();
                                    })
                                    .on_commit(
                                        move |value, _, cx| {
                                            commit
                                                .update(cx, |this, _| {
                                                    this.volumes.remove(&commit_key)
                                                })
                                                .ok();
                                            save(None, Some(value.round() as u32), cx);
                                        },
                                    ),
                                ),
                            )
                            .child(percent(
                                volume,
                                if enabled {
                                    p.foreground_muted
                                } else {
                                    p.foreground_faint
                                },
                            )),
                    ),
            )
            .when_some(meter, |this, meter| {
                // Spacers mirror the checkbox and icon columns above.
                this.child(
                    div()
                        .mt_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_none().w(px(16.)))
                        .child(div().flex_none().w(px(28.)))
                        .child(meter),
                )
            })
            .into_any_element()
    }

    /// `AudioLevelMeter`: OBS's color zones over -60..0 dBFS, with the peak
    /// held for a moment.
    fn meter(&mut self, key: &str, peak: f32, active: bool, cx: &App) -> Div {
        let p = cx.palette();
        let fraction = if active && peak > 0. {
            meter_fraction(20. * peak.log10())
        } else {
            0.
        };
        let now = Instant::now();
        let held = self.peaks.entry(key.to_owned()).or_insert((0., now));
        if fraction >= held.0 || now.duration_since(held.1) > PEAK_HOLD || !active {
            *held = (fraction, now);
        }
        let held = held.0;
        let yellow = meter_fraction(-20.);
        let red = meter_fraction(-9.);
        let zones = [
            (0., yellow, rgb(0x22c55e)),
            (yellow, red, rgb(0xeab308)),
            (red, 1., rgb(0xef4444)),
        ];
        let zone = |start: f32, end: f32, color: Rgba, opacity: f32| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(start))
                .w(relative((end - start).max(0.)))
                .bg(Hsla::from(color).opacity(opacity))
                .when(start == 0., |this| this.rounded_l_full())
                .when(end >= 1., |this| this.rounded_r_full())
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(4.))
            .rounded_full()
            .bg(p.surface_raised)
            .when(!active, |this| this.opacity(0.4))
            .children(zones.map(|(start, end, color)| zone(start, end, color, 0.25)))
            .children(
                zones
                    .into_iter()
                    .filter(|(start, _, _)| *start < fraction)
                    .map(|(start, end, color)| zone(start, end.min(fraction), color, 1.)),
            )
            .when(held > 0., |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(held))
                        .w(px(1.))
                        .bg(p.foreground.opacity(0.7)),
                )
            })
    }
}

impl Render for DesktopAudioPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(settings), Some(status)) = (recording::settings(cx), recording::status(cx))
        else {
            return match recording::load_error(cx) {
                Some(_) => recording::notice(&[], cx).unwrap_or_else(|| Empty.into_any_element()),
                None => loading(cx).into_any_element(),
            };
        };
        let busy = recording::busy(cx);
        let limit = enabled_sources(&settings) >= MAX_SOURCES;
        // Null until the first sample, so the meters stay hidden while the
        // recorder can't measure.
        let levels: Option<HashMap<String, f32>> = cx
            .global::<Desktop>()
            .audio_levels
            .clone()
            .and_then(|value| serde_json::from_value::<Vec<RecordingAudioLevel>>(value).ok())
            .map(|levels| {
                levels
                    .into_iter()
                    .map(|level| (level_key(&level), level.peak))
                    .collect()
            });
        let mode = select(
            "desktop-recording-audio-mode",
            Some(settings.audio_mode.clone()),
            &self.popups,
            cx,
        )
        .options(options(&MODES, mode_label))
        .disabled(busy)
        .width(px(160.))
        .on_select(|mode, _, cx| recording::update(cx, |next| next.audio_mode = mode));
        let mut panel = sections().children(recording::notice(&[], cx)).child(
            subsection(t("Audio source"), None, None, cx).child(setting_rows(
                [Row::new(t("Capture audio from")).label()
                    .description(t(
                        "Mix selected playback devices and microphones, or application audio streams.",
                    ))
                    .control(mode)
                    .into_any_element()],
                cx,
            )),
        );
        if settings.audio_mode == RecordingAudioMode::Devices {
            panel =
                panel.children(self.devices(&settings, &status, &levels, false, busy, limit, cx));
        } else {
            panel = panel
                .child(self.applications(&settings, &status, &levels, busy, limit, cx))
                // Microphones aren't application streams, so input devices
                // stay manageable for voice-over alongside the app audio.
                .children(self.devices(&settings, &status, &levels, true, busy, limit, cx));
        }
        panel.into_any_element()
    }
}

/// `RecordingAudioDeviceView`: a selection and whether the device exists now.
struct DeviceView {
    selection: RecordingAudioDeviceSelection,
    available: bool,
}

/// `mergeAudioDevices`: present devices with their saved selection, then
/// saved devices that are gone. Output first, the default first, by label.
fn merge_devices(
    status: &RecordingStatus,
    selected: &[RecordingAudioDeviceSelection],
) -> Vec<DeviceView> {
    let mut devices: Vec<DeviceView> = Vec::new();
    for device in &status.available_audio_devices {
        if devices
            .iter()
            .any(|view| view.selection.kind == device.kind && view.selection.id == device.id)
        {
            continue;
        }
        let saved = selected
            .iter()
            .find(|item| item.kind == device.kind && item.id == device.id);
        devices.push(DeviceView {
            selection: RecordingAudioDeviceSelection {
                id: device.id.clone(),
                label: device.label.clone(),
                kind: device.kind.clone(),
                enabled: saved.is_some_and(|saved| saved.enabled),
                volume: saved.map_or(100, |saved| saved.volume),
            },
            available: true,
        });
    }
    for device in selected {
        if !devices
            .iter()
            .any(|view| view.selection.kind == device.kind && view.selection.id == device.id)
        {
            devices.push(DeviceView {
                selection: device.clone(),
                available: false,
            });
        }
    }
    devices.sort_by(|left, right| {
        let (left, right) = (&left.selection, &right.selection);
        (left.kind == RecordingAudioDeviceKind::Input)
            .cmp(&(right.kind == RecordingAudioDeviceKind::Input))
            .then((right.id == "default").cmp(&(left.id == "default")))
            .then(left.label.to_lowercase().cmp(&right.label.to_lowercase()))
            .then(left.id.cmp(&right.id))
    });
    devices
}

fn upsert_device(
    devices: &mut Vec<RecordingAudioDeviceSelection>,
    device: RecordingAudioDeviceSelection,
) {
    match devices
        .iter_mut()
        .find(|item| item.kind == device.kind && item.id == device.id)
    {
        Some(item) => *item = device,
        None => devices.push(device),
    }
}

/// `mergeAudioApplications`: running applications, with saved ones' choices.
fn merge_applications(
    available: &[RecordingAudioApplicationSelection],
    selected: &[RecordingAudioApplicationSelection],
) -> Vec<RecordingAudioApplicationSelection> {
    let mut applications: Vec<RecordingAudioApplicationSelection> = Vec::new();
    for application in available {
        applications.retain(|item| item.id != application.id);
        applications.push(application.clone());
    }
    for application in selected {
        let mut merged = applications
            .iter()
            .find(|item| item.id == application.id)
            .cloned()
            .unwrap_or_else(|| application.clone());
        merged.enabled = application.enabled;
        merged.volume = application.volume;
        match applications
            .iter_mut()
            .find(|item| item.id == application.id)
        {
            Some(item) => *item = merged,
            None => applications.push(merged),
        }
    }
    applications
}

/// `enabledAudioSourceCount`: what the recorder's audio graph would capture.
fn enabled_sources(settings: &RecordingSettings) -> usize {
    let devices = settings
        .audio_devices
        .iter()
        .filter(|device| device.enabled);
    if settings.audio_mode != RecordingAudioMode::Applications {
        return devices.count();
    }
    devices
        .filter(|device| device.kind == RecordingAudioDeviceKind::Input)
        .count()
        + settings
            .audio_applications
            .iter()
            .filter(|application| application.enabled && !application.window.is_empty())
            .count()
}

fn level_key(level: &RecordingAudioLevel) -> String {
    match level.target {
        RecordingAudioLevelTarget::Device => format!(
            "device:{}:{}",
            level.kind.as_ref().map_or("", kind_id),
            level.id
        ),
        RecordingAudioLevelTarget::Application => format!("application:{}", level.id),
    }
}

fn meter_fraction(db: f32) -> f32 {
    (1. - db / -60.).clamp(0., 1.)
}

fn kind_id(kind: &RecordingAudioDeviceKind) -> &'static str {
    match kind {
        RecordingAudioDeviceKind::Output => "output",
        RecordingAudioDeviceKind::Input => "input",
    }
}

fn kind_label(kind: &RecordingAudioDeviceKind) -> SharedString {
    match kind {
        RecordingAudioDeviceKind::Output => t("Output"),
        RecordingAudioDeviceKind::Input => t("Input"),
    }
}

fn mode_label(mode: &RecordingAudioMode) -> SharedString {
    match mode {
        RecordingAudioMode::Devices => t("Devices"),
        RecordingAudioMode::Applications => t("Applications"),
    }
}
