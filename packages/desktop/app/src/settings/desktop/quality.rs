//! Settings › Desktop › Quality (`DesktopQualitySettings`): the quality
//! presets (`QualitySection`), the encoder grid (`EncodingSettingsGrid`),
//! and the replay buffer (`ReplayBufferSection`).

use alloy_desktop::recording_host::RecordingSettings;
use alloy_recorder::types::{
    RecordingBitrate, RecordingBufferStorage, RecordingCodec, RecordingEncoder,
    RecordingQualityProfile, RecordingQualitySettings, RecordingResolution, RecordingStatus,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{t, tf};
use crate::settings::desktop as recording;
use crate::settings::panel::{
    HasPopups, Popups, Row, loading, options, sections, select, subsection,
};
use crate::theme::ActivePalette;
use crate::ui::controls::{SelectOption, Slider, setting_rows};
use crate::ui::{RADIUS_MD, TextScale, icon_sized};

const RESOLUTIONS: [RecordingResolution; 5] = [
    RecordingResolution::Source,
    RecordingResolution::R720p,
    RecordingResolution::R1080p,
    RecordingResolution::R1440p,
    RecordingResolution::R2160p,
];
const FRAME_RATES: [u32; 3] = [30, 60, 120];
const BITRATES: [&str; 11] = [
    "auto", "5", "10", "15", "20", "25", "30", "35", "40", "45", "50",
];
const ENCODERS: [RecordingEncoder; 2] = [RecordingEncoder::Hardware, RecordingEncoder::Software];
const BUFFER_STORAGE: [RecordingBufferStorage; 2] =
    [RecordingBufferStorage::Memory, RecordingBufferStorage::Disk];

/// `RECORDING_QUALITY_PRESETS`: resolution, frame rate and bitrate; encoder,
/// GPU and codec stay as they are.
const PRESETS: [(RecordingQualityProfile, RecordingResolution, u32, &str); 3] = [
    (
        RecordingQualityProfile::Low,
        RecordingResolution::R720p,
        30,
        "5",
    ),
    (
        RecordingQualityProfile::Standard,
        RecordingResolution::R1080p,
        60,
        "15",
    ),
    (
        RecordingQualityProfile::High,
        RecordingResolution::R1440p,
        60,
        "30",
    ),
];

pub struct DesktopQualityPanel {
    popups: Popups,
    /// The replay buffer slider while dragged, saved once on release.
    buffer: Option<f32>,
}

impl HasPopups for DesktopQualityPanel {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl DesktopQualityPanel {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            popups: Popups::default(),
            buffer: None,
        }
    }

    /// `EncodingSettingsGrid`.
    fn encoding(
        &self,
        settings: &RecordingSettings,
        status: &RecordingStatus,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let gpu = listed_gpu(&status.available_gpus, &settings.gpu);
        let mut gpus = vec!["auto".to_owned()];
        for option in status.available_gpus.iter().chain([&gpu]) {
            if !option.is_empty() && !gpus.contains(option) {
                gpus.push(option.clone());
            }
        }
        let mut codecs: Vec<RecordingCodec> = Vec::new();
        for codec in &status.available_codecs {
            if !codecs.contains(codec) {
                codecs.push(codec.clone());
            }
        }
        let supported = codecs.clone();
        let mut codec_options: Vec<SelectOption<RecordingCodec>> = codecs
            .iter()
            .map(|codec| SelectOption::new(codec.clone(), codec_label(codec)))
            .collect();
        // A saved codec this machine can't encode stays listed, disabled.
        if !supported.contains(&settings.codec) {
            let mut option = SelectOption::new(
                settings.codec.clone(),
                format!("{} {}", codec_label(&settings.codec), t("(unsupported)")),
            );
            option.disabled = true;
            codec_options.push(option);
        }
        let fields = [
            field(
                t("Resolution"),
                select(
                    "desktop-recording-resolution",
                    Some(settings.resolution.clone()),
                    &self.popups,
                    cx,
                )
                .options(options(&RESOLUTIONS, resolution_label))
                .disabled(busy)
                .on_select(|resolution, _, cx| {
                    custom_quality(cx, |quality| quality.resolution = resolution)
                }),
                cx,
            ),
            field(
                t("Frame rate"),
                select(
                    "desktop-recording-fps",
                    Some(settings.fps),
                    &self.popups,
                    cx,
                )
                .options(options(&FRAME_RATES, |fps| {
                    format!("{fps} {}", t("FPS")).into()
                }))
                .disabled(busy)
                .on_select(|fps, _, cx| custom_quality(cx, |quality| quality.fps = fps)),
                cx,
            ),
            field(
                t("Bitrate"),
                select(
                    "desktop-recording-bitrate",
                    Some(settings.bitrate.0.clone()),
                    &self.popups,
                    cx,
                )
                .options(options(&BITRATES.map(str::to_owned), |bitrate| {
                    bitrate_label(bitrate)
                }))
                .disabled(busy)
                .on_select(|bitrate, _, cx| {
                    custom_quality(cx, |quality| quality.bitrate = RecordingBitrate(bitrate))
                }),
                cx,
            ),
            field(
                t("Video encoder"),
                select(
                    "desktop-recording-encoder",
                    Some(settings.encoder.clone()),
                    &self.popups,
                    cx,
                )
                .options(options(&ENCODERS, encoder_label))
                .disabled(busy)
                .on_select(|encoder, _, cx| {
                    recording::update(cx, |next| {
                        if encoder == RecordingEncoder::Software {
                            next.codec = RecordingCodec::H264;
                        }
                        next.encoder = encoder;
                    })
                }),
                cx,
            ),
            field(
                t("Codec"),
                select(
                    "desktop-recording-codec",
                    Some(settings.codec.clone()),
                    &self.popups,
                    cx,
                )
                .options(codec_options)
                .disabled(busy || codecs.is_empty())
                .on_select(|codec, _, cx| recording::update(cx, |next| next.codec = codec)),
                cx,
            ),
            field(
                t("GPU"),
                select("desktop-recording-gpu", Some(gpu), &self.popups, cx)
                    .options(options(&gpus, |gpu| gpu_label(gpu)))
                    .disabled(busy || settings.encoder == RecordingEncoder::Software)
                    .on_select(|gpu, _, cx| recording::update(cx, |next| next.gpu = gpu)),
                cx,
            ),
        ];
        let mut fields = fields.into_iter();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children((0..2).map(|_| div().flex().gap_3().children(fields.by_ref().take(3))))
            .into_any_element()
    }

    /// `ReplayBufferSection`.
    fn replay_buffer(
        &self,
        settings: &RecordingSettings,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let seconds = self.buffer.unwrap_or(settings.replay_buffer_seconds as f32);
        let change = cx.weak_entity();
        let commit = cx.weak_entity();
        subsection(t("Replay buffer"), None, None, cx)
            .child(setting_rows(
                [
                    Row::new(t("Replay buffer"))
                        .label()
                        .description(t("The rolling window the clip hotkey saves."))
                        .control(
                            div()
                                .flex()
                                .w(px(224.))
                                .items_center()
                                .gap_3()
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Slider::new("desktop-recording-buffer", seconds)
                                            .range(15., 600.)
                                            .step(15.)
                                            .disabled(busy)
                                            .on_change(move |value, _, cx| {
                                                change
                                                    .update(cx, |this, cx| {
                                                        this.buffer = Some(value);
                                                        cx.notify();
                                                    })
                                                    .ok();
                                            })
                                            .on_commit(move |value, _, cx| {
                                                commit
                                                    .update(cx, |this, _| this.buffer = None)
                                                    .ok();
                                                recording::update(cx, |next| {
                                                    next.replay_buffer_seconds =
                                                        value.round() as u32
                                                });
                                            }),
                                    ),
                                )
                                .child(
                                    div()
                                        .min_w(px(56.))
                                        .px_2()
                                        .py_1()
                                        .rounded(px(RADIUS_MD))
                                        .border_1()
                                        .border_color(p.border)
                                        .bg(p.surface_raised)
                                        .text_center()
                                        .fs_xs()
                                        .medium()
                                        .child(recording::duration(seconds.round() as u32)),
                                ),
                        )
                        .into_any_element(),
                    Row::new(t("Buffer storage"))
                        .label()
                        .description(t("Where replay video is kept before a clip is saved."))
                        .control(
                            select(
                                "desktop-recording-buffer-storage",
                                Some(settings.buffer_storage.clone()),
                                &self.popups,
                                cx,
                            )
                            .options(options(&BUFFER_STORAGE, buffer_storage_label))
                            .disabled(busy)
                            .width(px(128.))
                            .on_select(|storage, _, cx| {
                                recording::update(cx, |next| next.buffer_storage = storage)
                            }),
                        )
                        .into_any_element(),
                ],
                cx,
            ))
            .into_any_element()
    }
}

impl Render for DesktopQualityPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(settings), Some(status)) = (recording::settings(cx), recording::status(cx))
        else {
            return match recording::load_error(cx) {
                Some(_) => recording::notice(&[], cx).unwrap_or_else(|| Empty.into_any_element()),
                None => loading(cx).into_any_element(),
            };
        };
        let busy = recording::busy(cx);
        let custom = &settings.custom_quality;
        let cards = PRESETS
            .iter()
            .map(|(profile, resolution, fps, bitrate)| {
                let (fps, bitrate) = (*fps, *bitrate);
                preset_card(
                    profile_label(profile),
                    resolution,
                    fps,
                    bitrate,
                    settings.quality_profile == *profile,
                    busy,
                    move |cx| {
                        let quality = RecordingQualitySettings {
                            resolution: resolution.clone(),
                            fps,
                            bitrate: RecordingBitrate(bitrate.to_owned()),
                        };
                        recording::update(cx, |next| apply_quality(next, quality, profile.clone()))
                    },
                    cx,
                )
            })
            .chain([preset_card(
                t("Custom"),
                &custom.resolution,
                custom.fps,
                &custom.bitrate.0,
                settings.quality_profile == RecordingQualityProfile::Custom,
                busy,
                |cx| {
                    recording::update(cx, |next| {
                        let quality = next.custom_quality.clone();
                        apply_quality(next, quality, RecordingQualityProfile::Custom)
                    })
                },
                cx,
            )])
            .collect::<Vec<_>>();
        sections()
            .children(recording::notice(&[], cx))
            .child(
                subsection(t("Quality preset"), None, None, cx)
                    .child(div().flex().gap_3().children(cards)),
            )
            .child(
                subsection(t("Video encoding"), None, None, cx)
                    .child(self.encoding(&settings, &status, busy, cx)),
            )
            .child(self.replay_buffer(&settings, busy, cx))
            .into_any_element()
    }
}

/// `applyQualitySettings` under a profile.
fn apply_quality(
    next: &mut RecordingSettings,
    quality: RecordingQualitySettings,
    profile: RecordingQualityProfile,
) {
    next.resolution = quality.resolution;
    next.fps = quality.fps;
    next.bitrate = quality.bitrate;
    next.quality_profile = profile;
}

/// `updateCustomQuality`: a change to resolution, frame rate or bitrate
/// becomes the custom profile.
fn custom_quality(cx: &mut App, change: impl FnOnce(&mut RecordingQualitySettings)) {
    recording::update(cx, |next| {
        let mut quality = RecordingQualitySettings {
            resolution: next.resolution.clone(),
            fps: next.fps,
            bitrate: next.bitrate.clone(),
        };
        change(&mut quality);
        next.custom_quality = quality.clone();
        apply_quality(next, quality, RecordingQualityProfile::Custom);
    });
}

/// `EncodingField`: an xs label over a full-width select.
fn field<K: Clone + PartialEq + 'static>(
    label: SharedString,
    select: crate::ui::controls::Select<K>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .fs_xs()
                .medium()
                .text_color(cx.palette().foreground)
                .child(label),
        )
        .child(select.width(relative(1.)))
}

/// `PresetCard`.
#[allow(clippy::too_many_arguments)]
fn preset_card(
    label: SharedString,
    resolution: &RecordingResolution,
    fps: u32,
    bitrate: &str,
    active: bool,
    disabled: bool,
    on_select: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let p = cx.palette().clone();
    let hover_border = p.border_strong;
    div()
        .id(SharedString::from(format!("preset-{label}")))
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .px_3()
        .py(px(10.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .map(|this| {
            if active {
                this.border_color(p.accent_border)
                    .bg(p.accent.opacity(0.05))
            } else {
                this.border_color(p.border)
                    .hover(move |style| style.border_color(hover_border).bg(white().opacity(0.03)))
            }
        })
        .when(disabled, |this| this.opacity(0.6))
        .when(!disabled, |this| {
            this.cursor_pointer()
                .on_click(move |_, _, cx| on_select(cx))
        })
        .when(active, |this| {
            this.child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .child(icon_sized("check", 14., p.accent)),
            )
        })
        .child(div().pr_5().fs_sm().medium().child(label))
        .child(div().fs_xs().text_color(p.foreground_dim).child(tf(
            "{resolution} · {fps} FPS",
            &[("fps", &fps), ("resolution", &resolution_label(resolution))],
        )))
        .child(div().fs_xs().text_color(p.foreground_faint).child(tf(
            "≈ {size}/hr",
            &[(
                "size",
                &recording::bytes(hourly_bytes(resolution, fps, bitrate)),
            )],
        )))
        .into_any_element()
}

/// `estimateHourlyBytes`: an "auto" bitrate assumes a rough rate per
/// resolution at 60 FPS.
fn hourly_bytes(resolution: &RecordingResolution, fps: u32, bitrate: &str) -> u64 {
    let mbps = match bitrate.parse::<f64>() {
        Ok(mbps) => mbps,
        Err(_) => {
            let auto = match resolution {
                RecordingResolution::Source => 24.,
                RecordingResolution::R720p => 8.,
                RecordingResolution::R1080p => 16.,
                RecordingResolution::R1440p => 32.,
                RecordingResolution::R2160p => 64.,
            };
            auto * fps as f64 / 60.
        }
    };
    (mbps * 450_000_000.).round() as u64
}

/// `listedGpu`: a saved adapter index goes stale when the order changes, and
/// the recorder then follows the name.
fn listed_gpu(available: &[String], selected: &str) -> String {
    if selected == "auto" || available.iter().any(|gpu| gpu == selected) {
        return selected.to_owned();
    }
    let label = gpu_label(selected);
    available
        .iter()
        .find(|gpu| gpu_label(gpu) == label)
        .cloned()
        .unwrap_or_else(|| selected.to_owned())
}

/// `gpuLabel`: "adapter:<index>:<name>" shows its name.
fn gpu_label(value: &str) -> SharedString {
    if value == "auto" {
        return t("Auto");
    }
    let Some(rest) = value.strip_prefix("adapter:") else {
        return value.to_owned().into();
    };
    let (index, name) = rest.split_once(':').unwrap_or((rest, ""));
    if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
        return value.to_owned().into();
    }
    match name.trim() {
        "" => tf("GPU {index}", &[("index", &index)]),
        name => name.to_owned().into(),
    }
}

fn resolution_label(resolution: &RecordingResolution) -> SharedString {
    match resolution {
        RecordingResolution::Source => t("Source"),
        RecordingResolution::R720p => "720p".into(),
        RecordingResolution::R1080p => "1080p".into(),
        RecordingResolution::R1440p => "1440p".into(),
        RecordingResolution::R2160p => "4K".into(),
    }
}

fn bitrate_label(bitrate: &str) -> SharedString {
    if bitrate == "auto" {
        t("Auto")
    } else {
        format!("{bitrate}M").into()
    }
}

fn encoder_label(encoder: &RecordingEncoder) -> SharedString {
    match encoder {
        RecordingEncoder::Hardware => t("GPU"),
        RecordingEncoder::Software => t("CPU"),
    }
}

fn codec_label(codec: &RecordingCodec) -> &'static str {
    match codec {
        RecordingCodec::H264 => "H.264",
        RecordingCodec::Hevc => "HEVC",
        RecordingCodec::Av1 => "AV1",
    }
}

fn buffer_storage_label(storage: &RecordingBufferStorage) -> SharedString {
    match storage {
        RecordingBufferStorage::Memory => t("Memory"),
        RecordingBufferStorage::Disk => t("Disk"),
    }
}

fn profile_label(profile: &RecordingQualityProfile) -> SharedString {
    match profile {
        RecordingQualityProfile::Low => t("Low"),
        RecordingQualityProfile::Standard => t("Standard"),
        RecordingQualityProfile::High => t("High"),
        RecordingQualityProfile::Custom => t("Custom"),
    }
}
