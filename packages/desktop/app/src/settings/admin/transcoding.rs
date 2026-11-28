//! Settings › Administration › Transcoding (`AdminTranscodingPanel`): codec
//! and encoder (`TranscodingSettingsContent`), the rendition ladder
//! (`TranscodingLadder`), and their checks (`admin-transcoding-validation.ts`),
//! one form in the save bar.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reqwest::Method;

use super::{SaveBarForm, frame, pending, reset_button, resettable_input, resettable_select};
use crate::api::admin::{
    AdminConfig, EncoderProbe, HardwareAcceleration, ProbeStatus, RenditionTier,
    TranscodingCapabilities, TranscodingConfig, VideoCodec,
};
use crate::app::AppState;
use crate::i18n::{t, tf, tp};
use crate::runtime;
use crate::settings::admin as admin_config;
use crate::settings::panel::{
    Feedback, HasPopups, Popups, Row, feedback_button, options, sections, select, subsection,
};
use crate::settings::save::FormSnapshot;
use crate::theme::ActivePalette;
use crate::ui::controls::{SelectOption, Tone, badge, callout, setting_rows};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_SM, TextScale};

const VIDEO_CODECS: [VideoCodec; 3] = [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1];
const ACCELERATIONS: [HardwareAcceleration; 5] = [
    HardwareAcceleration::None,
    HardwareAcceleration::Nvenc,
    HardwareAcceleration::Qsv,
    HardwareAcceleration::Vaapi,
    HardwareAcceleration::Videotoolbox,
];
const AUDIO_BITRATES: [u32; 7] = [64, 96, 128, 160, 192, 256, 320];
const COMMON_TIER_HEIGHTS: [f64; 8] = [2160., 1440., 1080., 720., 480., 360., 240., 144.];
const MAX_TIERS: usize = 6;
/// `suggestMaxrateKbps`'s anchors: height, kbps.
const MAXRATE_ANCHORS: [(f64, f64); 5] = [
    (480., 2500.),
    (720., 5000.),
    (1080., 8000.),
    (1440., 12000.),
    (2160., 20000.),
];
/// Column widths of the ladder table, the codec column flexing between.
const COLUMNS: [f32; 6] = [112., 96., 80., 112., 88., 32.];

/// A ladder row's values. A blank or non-numeric field reads as NaN, so
/// the row can say what's missing.
#[derive(Clone, PartialEq)]
struct TierValues {
    height: f64,
    max_fps: f64,
    maxrate: f64,
    codec: Option<VideoCodec>,
    og: bool,
}

/// `LadderTier`.
struct Tier {
    height: Entity<InputState>,
    max_fps: Entity<InputState>,
    maxrate: Entity<InputState>,
    codec: Option<VideoCodec>,
    og: bool,
    _subscriptions: Vec<Subscription>,
}

/// `TranscodingForm` without its tiers' inputs.
#[derive(Clone, PartialEq)]
struct Form {
    video_codec: VideoCodec,
    acceleration: HardwareAcceleration,
    vaapi_device: String,
    quality: u32,
    audio_bitrate: u32,
    tiers: Vec<TierValues>,
}

enum Capabilities {
    Loading,
    Loaded(TranscodingCapabilities),
    Failed(String),
}

#[derive(Default)]
struct RowErrors {
    height: Option<SharedString>,
    max_fps: Option<SharedString>,
    maxrate: Option<SharedString>,
    codec: Option<SharedString>,
}

impl RowErrors {
    /// `firstTierError`.
    fn first(&self) -> Option<SharedString> {
        self.height
            .clone()
            .or_else(|| self.max_fps.clone())
            .or_else(|| self.maxrate.clone())
            .or_else(|| self.codec.clone())
    }
}

/// `validateForm`'s result.
struct Validation {
    rows: Vec<RowErrors>,
    form_message: Option<SharedString>,
    vaapi_message: Option<SharedString>,
    valid: bool,
    message: Option<SharedString>,
}

pub struct AdminTranscodingPanel {
    config: Option<Rc<AdminConfig>>,
    capabilities: Capabilities,
    detect: Feedback,
    video_codec: VideoCodec,
    acceleration: HardwareAcceleration,
    vaapi: Entity<InputState>,
    quality: u32,
    audio_bitrate: u32,
    tiers: Vec<Tier>,
    popups: Popups,
    saving: bool,
    form: SaveBarForm,
    _subscription: Subscription,
}

impl HasPopups for AdminTranscodingPanel {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl AdminTranscodingPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let vaapi = cx.new(|cx| InputState::new(window, cx).placeholder("/dev/dri/renderD128"));
        let subscription = cx.subscribe(&vaapi, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        admin_config::load(cx);
        admin_config::observe(window, cx, Self::adopt);
        let mut this = Self {
            config: None,
            capabilities: Capabilities::Loading,
            detect: Feedback::Idle,
            video_codec: VideoCodec::H264,
            acceleration: HardwareAcceleration::None,
            vaapi,
            quality: 22,
            audio_bitrate: 128,
            tiers: Vec::new(),
            popups: Popups::default(),
            saving: false,
            form: SaveBarForm::new("admin-transcoding", cx),
            _subscription: subscription,
        };
        this.fetch_capabilities(false, cx).detach();
        this
    }

    /// The saved config is the source of truth: the form takes over a new
    /// one while untouched.
    fn adopt(&mut self, config: Rc<AdminConfig>, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.is_none() || !self.dirty(cx) {
            self.reset(form_from_config(&config.transcoding), window, cx);
        }
        self.config = Some(config);
        cx.notify();
    }

    fn reset(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        self.video_codec = form.video_codec;
        self.acceleration = form.acceleration;
        self.vaapi.update(cx, |input, cx| {
            input.set_value(form.vaapi_device, window, cx)
        });
        self.quality = form.quality;
        self.audio_bitrate = form.audio_bitrate;
        self.tiers = form
            .tiers
            .iter()
            .map(|tier| self.tier(tier, window, cx))
            .collect();
    }

    fn tier(&self, values: &TierValues, window: &mut Window, cx: &mut Context<Self>) -> Tier {
        let mut subscriptions = Vec::new();
        let mut input = |value: f64, cx: &mut Context<Self>| {
            let input = cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_text_align(TextAlign::Right, cx);
                input.set_value(number_text(value), window, cx);
                input
            });
            subscriptions.push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
            input
        };
        let (height, max_fps, maxrate) = (
            input(values.height, cx),
            input(values.max_fps, cx),
            input(values.maxrate, cx),
        );
        Tier {
            height,
            max_fps,
            maxrate,
            codec: values.codec,
            og: values.og,
            _subscriptions: subscriptions,
        }
    }

    fn values(&self, cx: &App) -> Form {
        let field = |input: &Entity<InputState>| parse_number(&input.read(cx).value());
        Form {
            video_codec: self.video_codec,
            acceleration: self.acceleration,
            vaapi_device: self.vaapi.read(cx).value().to_string(),
            quality: self.quality,
            audio_bitrate: self.audio_bitrate,
            tiers: self
                .tiers
                .iter()
                .map(|tier| TierValues {
                    height: field(&tier.height),
                    max_fps: field(&tier.max_fps),
                    maxrate: field(&tier.maxrate),
                    codec: tier.codec,
                    og: tier.og,
                })
                .collect(),
        }
    }

    /// `formsEqual`, negated.
    fn dirty(&self, cx: &App) -> bool {
        self.config
            .as_ref()
            .is_some_and(|config| self.values(cx) != form_from_config(&config.transcoding))
    }

    fn capabilities(&self) -> Option<&TranscodingCapabilities> {
        match &self.capabilities {
            Capabilities::Loaded(capabilities) => Some(capabilities),
            _ => None,
        }
    }

    fn fetch_capabilities(
        &mut self,
        refresh: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let Some(api) = AppState::api(cx) else {
            return Task::ready(Err(t("Couldn't detect encoders").to_string()));
        };
        let task = runtime::io(async move { api.transcoding_capabilities(refresh).await });
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .map_err(|error| admin_config::error_text(&error, "Couldn't detect encoders"));
            this.update(cx, |this, cx| {
                match &result {
                    Ok(capabilities) => {
                        this.capabilities = Capabilities::Loaded(capabilities.clone())
                    }
                    // A failed re-detect keeps what the last probe found.
                    Err(error) if this.capabilities().is_none() => {
                        this.capabilities = Capabilities::Failed(error.clone())
                    }
                    Err(_) => {}
                }
                if let (true, Err(error)) = (refresh, &result) {
                    toast::error(error.clone(), cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn redetect(&mut self, cx: &mut Context<Self>) {
        let task = self.fetch_capabilities(true, cx);
        Feedback::run(
            cx.weak_entity(),
            |this: &mut Self| &mut this.detect,
            task,
            cx,
        )
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let form = self.values(cx);
        let validation = validate(&form, self.capabilities());
        if !validation.valid {
            let message = validation
                .message
                .unwrap_or_else(|| t("Fix the invalid settings before saving."));
            return Task::ready(Err(message.to_string()));
        }
        // Rows stay put while being edited; they settle into order on save.
        let body = TranscodingConfig {
            video_codec: form.video_codec,
            hardware_acceleration: form.acceleration,
            vaapi_device: form.vaapi_device.trim().to_owned(),
            quality: form.quality,
            audio_bitrate_kbps: form.audio_bitrate,
            tiers: sort_tiers(form.tiers)
                .into_iter()
                .map(|tier| RenditionTier {
                    height: tier.height as u32,
                    max_fps: tier.max_fps as u32,
                    maxrate_kbps: tier.maxrate as u32,
                    codec: tier.codec,
                    og: tier.og,
                })
                .collect(),
        };
        let body = serde_json::to_value(body).unwrap_or_default();
        self.saving = true;
        cx.notify();
        let task = admin_config::save(Method::PATCH, "transcoding", body, false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if let Ok(config) = &result {
                    this.reset(form_from_config(&config.transcoding), window, cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(config) = self.config.clone() {
            self.reset(form_from_config(&config.transcoding), window, cx);
        }
    }

    fn add_tier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tiers.len() >= MAX_TIERS {
            return;
        }
        let mut tiers = self.values(cx).tiers;
        let height = next_tier_height(&tiers);
        tiers.push(TierValues {
            height,
            max_fps: 60.,
            maxrate: suggest_maxrate(height),
            codec: None,
            og: false,
        });
        self.set_tiers(sort_tiers(tiers), window, cx);
    }

    fn set_tiers(&mut self, tiers: Vec<TierValues>, window: &mut Window, cx: &mut Context<Self>) {
        self.tiers = tiers
            .iter()
            .map(|tier| self.tier(tier, window, cx))
            .collect();
        cx.notify();
    }

    /// `TranscodingChoiceSetting`.
    #[allow(clippy::too_many_arguments)]
    fn choice<K: Clone + PartialEq + 'static>(
        &self,
        id: &'static str,
        title: SharedString,
        description: SharedString,
        value: K,
        default: K,
        options: Vec<SelectOption<K>>,
        label: impl Fn(&K) -> SharedString,
        set: fn(&mut Self, K),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        let reset_view = view.clone();
        let reset_value = default.clone();
        Row::new(title)
            .label()
            .description(description)
            .align_start()
            .control(resettable_select(
                select(id, Some(value.clone()), &self.popups, cx)
                    .options(options)
                    .on_select(move |value, _, cx| {
                        view.update(cx, |this, cx| {
                            set(this, value);
                            cx.notify();
                        })
                        .ok();
                    }),
                192.,
                reset_button(
                    SharedString::from(format!("{id}-reset")),
                    value != default,
                    &label(&default),
                    false,
                    move |_, cx| {
                        let value = reset_value.clone();
                        reset_view
                            .update(cx, |this, cx| {
                                set(this, value);
                                cx.notify();
                            })
                            .ok();
                    },
                ),
            ))
            .into_any_element()
    }

    /// The hardware acceleration row, with its note on a failed probe.
    fn acceleration_row(&self, form: &Form, defaults: &Form, cx: &mut Context<Self>) -> AnyElement {
        let capabilities = self.capabilities();
        let options = ACCELERATIONS.map(|acceleration| {
            let unavailable = acceleration != HardwareAcceleration::None
                && capabilities.is_some_and(|capabilities| {
                    find_probe(capabilities, form.video_codec, acceleration)
                        .is_none_or(|probe| probe.status != ProbeStatus::Ok)
                });
            let label = if unavailable {
                format!(
                    "{} {}",
                    acceleration_label(acceleration),
                    t("(unavailable)")
                )
                .into()
            } else {
                acceleration_label(acceleration)
            };
            let mut option = SelectOption::new(acceleration, label);
            option.disabled = unavailable;
            option
        });
        let view = cx.weak_entity();
        let reset_view = view.clone();
        let default = defaults.acceleration;
        let probe = capabilities
            .filter(|_| form.acceleration != HardwareAcceleration::None)
            .and_then(|capabilities| find_probe(capabilities, form.video_codec, form.acceleration))
            .filter(|probe| probe.status != ProbeStatus::Ok);
        let p = cx.palette().clone();
        Row::new(t("Hardware acceleration")).label()
            .description(t(
                "Encoder used for GPU-accelerated encoding. Decoding and scaling always stay on the CPU.",
            ))
            .align_start()
            .control(resettable_select(
                select("transcoding-hwaccel", Some(form.acceleration), &self.popups, cx)
                    .options(options)
                    .on_select(move |acceleration, _, cx| {
                        view.update(cx, |this, cx| {
                            this.acceleration = acceleration;
                            cx.notify();
                        })
                        .ok();
                    }),
                224.,
                reset_button(
                    "transcoding-hwaccel-reset",
                    form.acceleration != default,
                    &acceleration_label(default),
                    false,
                    move |_, cx| {
                        reset_view
                            .update(cx, |this, cx| {
                                this.acceleration = default;
                                cx.notify();
                            })
                            .ok();
                    },
                ),
            ))
            .when_some(probe, |row, probe| {
                let values: [(&str, &dyn std::fmt::Display); 2] = [
                    ("backend", &acceleration_label(form.acceleration)),
                    ("codec", &codec_label(form.video_codec)),
                ];
                let message = if probe.status == ProbeStatus::Missing {
                    tf(
                        "This ffmpeg build has no {backend} encoder for {codec}. Pick another backend or install jellyfin-ffmpeg.",
                        &values,
                    )
                } else {
                    tf(
                        "The {backend} encoder for {codec} failed its test on this server. Pick another backend or check the GPU drivers.",
                        &values,
                    )
                };
                row.footer(callout(
                    Tone::Danger,
                    Some("triangle-alert"),
                    div().fs_xs().child(message).when_some(probe.error.clone(), |this, error| {
                        this.child(div().mt_1().fs_2xs().mono().text_color(p.foreground_muted).child(error))
                    }),
                    cx,
                ))
            })
            .into_any_element()
    }

    fn vaapi_row(
        &self,
        form: &Form,
        defaults: &Form,
        validation: &Validation,
        cx: &App,
    ) -> AnyElement {
        let p = cx.palette();
        let input = self.vaapi.clone();
        let default = defaults.vaapi_device.clone();
        let reset_value = default.clone();
        Row::new(t("VA-API device"))
            .label()
            .description(t("Render node passed to ffmpeg for VA-API encoding."))
            .align_start()
            .control(
                div()
                    .flex()
                    .flex_col()
                    .w_56()
                    .gap(px(6.))
                    .child(
                        resettable_input(
                            &self.vaapi,
                            reset_button(
                                "transcoding-vaapi-reset",
                                form.vaapi_device.trim() != default,
                                &default,
                                false,
                                move |window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.set_value(reset_value.clone(), window, cx)
                                    })
                                },
                            ),
                        )
                        .invalid(validation.vaapi_message.is_some()),
                    )
                    .when_some(validation.vaapi_message.clone(), |this, message| {
                        this.child(div().fs_2xs().text_color(p.danger).child(message))
                    }),
            )
            .into_any_element()
    }

    /// `TranscodingLadder`.
    fn ladder(
        &self,
        form: &Form,
        defaults: &Form,
        validation: &Validation,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let names = rendition_names(form);
        let og = effective_og_index(&form.tiers);
        let single = self.tiers.len() <= 1;
        let rows: Vec<AnyElement> = self
            .tiers
            .iter()
            .zip(&form.tiers)
            .enumerate()
            .map(|(index, (tier, values))| {
                let errors = &validation.rows[index];
                let codec_view = cx.weak_entity();
                let codec_options = std::iter::once(SelectOption::new(
                    None,
                    default_codec_label(form.video_codec),
                ))
                .chain(
                    VIDEO_CODECS.map(|codec| SelectOption::new(Some(codec), codec_label(codec))),
                );
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .when(index > 0, |this| this.border_t_1().border_color(p.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div().w(px(COLUMNS[0])).flex_none().flex().child(
                                    div()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(RADIUS_SM))
                                        .bg(p.surface_raised)
                                        .text_color(p.foreground_muted)
                                        .fs_2xs()
                                        .mono()
                                        .child(if values.height.is_finite() {
                                            names[index].clone()
                                        } else {
                                            "–".to_owned()
                                        }),
                                ),
                            )
                            .child(ladder_field(
                                &tier.height,
                                t("px"),
                                errors.height.is_some(),
                                COLUMNS[1],
                                cx,
                            ))
                            .child(ladder_field(
                                &tier.max_fps,
                                t("fps"),
                                errors.max_fps.is_some(),
                                COLUMNS[2],
                                cx,
                            ))
                            .child(ladder_field(
                                &tier.maxrate,
                                t("kbps"),
                                errors.maxrate.is_some(),
                                COLUMNS[3],
                                cx,
                            ))
                            .child(
                                div().flex_1().min_w(px(160.)).flex().child(
                                    select(
                                        SharedString::from(format!("ladder-codec-{index}")),
                                        Some(tier.codec),
                                        &self.popups,
                                        cx,
                                    )
                                    .options(codec_options)
                                    .on_select(
                                        move |codec, _, cx| {
                                            codec_view
                                                .update(cx, |this, cx| {
                                                    if let Some(tier) = this.tiers.get_mut(index) {
                                                        tier.codec = codec;
                                                    }
                                                    cx.notify();
                                                })
                                                .ok();
                                        },
                                    ),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(COLUMNS[4]))
                                    .flex_none()
                                    .flex()
                                    .justify_center()
                                    .child(preview_radio(index, index as isize == og, cx)),
                            )
                            .child(
                                Button::new(("ladder-remove", index))
                                    .ghost()
                                    .size(ButtonSize::Icon)
                                    .icon("trash")
                                    .tooltip(t("Remove tier"))
                                    .disabled(single)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.tiers.len() > 1 {
                                            let mut tiers = this.values(cx).tiers;
                                            tiers.remove(index);
                                            this.set_tiers(tiers, window, cx);
                                        }
                                    })),
                            ),
                    )
                    .when_some(errors.first(), |this, error| {
                        this.child(div().fs_2xs().text_color(p.danger).child(error))
                    })
                    .into_any_element()
            })
            .collect();
        let header = div()
            .flex()
            .gap_3()
            .px_3()
            .py_2()
            .bg(p.surface_raised.opacity(0.3))
            .text_color(p.foreground_muted)
            .fs_xs()
            .medium()
            .child(div().w(px(COLUMNS[0])).flex_none().child(t("Rendition")))
            .child(div().w(px(COLUMNS[1])).flex_none().child(t("Height")))
            .child(div().w(px(COLUMNS[2])).flex_none().child(t("Max FPS")))
            .child(div().w(px(COLUMNS[3])).flex_none().child(t("Max bitrate")))
            .child(div().flex_1().min_w(px(160.)).child(t("Codec")))
            .child(
                div()
                    .w(px(COLUMNS[4]))
                    .flex_none()
                    .text_center()
                    .child(t("Link preview")),
            )
            .child(div().w(px(COLUMNS[5])).flex_none());
        let defaults_tiers = defaults.tiers.clone();
        let reset = reset_button(
            "ladder-reset",
            sort_tiers(form.tiers.clone()) != sort_tiers(defaults.tiers.clone()),
            &tp(
                defaults.tiers.len() as u64,
                "{count} rendition",
                "{count} renditions",
                &[],
            ),
            false,
            {
                let view = cx.weak_entity();
                move |window, cx| {
                    let tiers = defaults_tiers.clone();
                    view.update(cx, |this, cx| this.set_tiers(tiers, window, cx))
                        .ok();
                }
            },
        );
        subsection(
            t("Rendition ladder"),
            Some(
                t("Every upload is encoded into these renditions. Tiers above the source resolution are skipped, and the selected link preview tier powers social embeds.")
                    .into_any_element(),
            ),
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(reset)
                    .child(
                        Button::new("ladder-add")
                            .secondary()
                            .icon("plus")
                            .label(t("Add tier"))
                            .disabled(self.tiers.len() >= MAX_TIERS)
                            .on_click(cx.listener(|this, _, window, cx| this.add_tier(window, cx))),
                    )
                    .into_any_element(),
            ),
            cx,
        )
        .child(
            div()
                .overflow_hidden()
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(p.border)
                .child(header)
                .child(div().border_t_1().border_color(p.border).children(rows)),
        )
        .when_some(validation.form_message.clone(), |this, message| {
            this.child(callout(Tone::Danger, Some("triangle-alert"), div().fs_xs().child(message), cx))
        })
        .into_any_element()
    }
}

impl Render for AdminTranscodingPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(config) = self.config.clone() else {
            return pending(cx);
        };
        let p = cx.palette().clone();
        let form = self.values(cx);
        let defaults = form_from_config(&config.defaults.transcoding);
        let validation = validate(&form, self.capabilities());
        let snapshot = FormSnapshot {
            dirty: self.dirty(cx),
            saving: self.saving,
            valid: validation.valid,
        };
        self.form.sync(snapshot, Self::save, Self::discard, cx);

        let description = match &self.capabilities {
            Capabilities::Loading => t("Detecting encoders...").into_any_element(),
            // A failed probe says nothing about ffmpeg; Re-detect retries.
            Capabilities::Failed(error) => div()
                .text_color(p.danger)
                .child(error.clone())
                .into_any_element(),
            Capabilities::Loaded(capabilities) => capabilities
                .version
                .clone()
                .map_or_else(|| t("ffmpeg not detected"), SharedString::from)
                .into_any_element(),
        };
        let action = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap_2()
            .when_some(
                self.capabilities()
                    .filter(|capabilities| capabilities.version.is_some()),
                |this, capabilities| {
                    this.child(badge(
                        ffmpeg_badge_label(capabilities),
                        if capabilities.jellyfin {
                            Tone::Accent
                        } else {
                            Tone::Neutral
                        },
                        cx,
                    ))
                },
            )
            .child(
                feedback_button(
                    "transcoding-redetect",
                    &self.detect,
                    "refresh-cw",
                    t("Re-detect"),
                    t("Detecting..."),
                    t("Detected"),
                    t("Try again"),
                )
                .secondary()
                .disabled(matches!(self.capabilities, Capabilities::Loading))
                .on_click(cx.listener(|this, _, _, cx| this.redetect(cx))),
            );

        let mut codec_rows = vec![
            self.choice(
                "transcoding-codec",
                t("Video codec"),
                t("Default codec for every rendition. Individual tiers in the ladder can override it."),
                form.video_codec,
                defaults.video_codec,
                options(&VIDEO_CODECS, |codec| codec_label(*codec)),
                |codec| codec_label(*codec),
                |this, codec| this.video_codec = codec,
                cx,
            ),
            self.acceleration_row(&form, &defaults, cx),
        ];
        if form.acceleration == HardwareAcceleration::Vaapi {
            codec_rows.push(self.vaapi_row(&form, &defaults, &validation, cx));
        }
        let kbps = |kbps: &u32| tf("{kbps} kbps", &[("kbps", kbps)]);
        let audio = self.choice(
            "transcoding-audio",
            t("Audio bitrate"),
            t("Stereo AAC bitrate applied to every rendition."),
            form.audio_bitrate,
            defaults.audio_bitrate,
            options(&AUDIO_BITRATES, kbps),
            kbps,
            |this, kbps| this.audio_bitrate = kbps,
            cx,
        );

        frame(
            sections()
                .child(
                    subsection(t("Codec & encoding"), Some(description), Some(action.into_any_element()), cx)
                        .child(setting_rows(codec_rows, cx)),
                )
                .child(subsection(t("Audio"), None, None, cx).child(setting_rows([audio], cx)))
                .child(self.ladder(&form, &defaults, &validation, cx))
                .child(div().fs_xs().text_color(p.foreground_dim).child(t(
                    "Changes apply to new uploads. Existing clips re-encode in the background and keep playing their current renditions until replacements are ready.",
                ))),
            cx,
        )
    }
}

/// `LadderField`: a right-aligned number with its unit at the end. The
/// number is mono; the unit (`InputGroupText`) keeps the body font.
fn ladder_field(
    input: &Entity<InputState>,
    unit: SharedString,
    invalid: bool,
    width: f32,
    cx: &App,
) -> Div {
    div().w(px(width)).flex_none().child(
        TextField::new(input)
            .mono()
            .text_right()
            .invalid(invalid)
            .suffix(
                div()
                    .font_family(crate::theme::FONT_SANS)
                    .fs_sm()
                    .text_color(cx.palette().foreground_muted)
                    .child(unit),
            ),
    )
}

/// `LadderPreviewRadio`.
fn preview_radio(
    index: usize,
    checked: bool,
    cx: &mut Context<AdminTranscodingPanel>,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let hover = p.neutral_800;
    div()
        .id(("ladder-og", index))
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(if checked {
            p.accent_border
        } else {
            p.neutral_500
        })
        .when(!checked, |this| {
            this.hover(move |style| style.border_color(hover))
        })
        .cursor_pointer()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(if checked {
                t("Link preview")
            } else {
                t("Use as link preview")
            })
            .build(window, cx)
        })
        .when(checked, |this| {
            this.child(div().size_2().rounded_full().bg(p.accent))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            for (tier_index, tier) in this.tiers.iter_mut().enumerate() {
                tier.og = tier_index == index;
            }
            cx.notify();
        }))
}

/// `formFromConfig`: tiers in rendition order.
fn form_from_config(config: &TranscodingConfig) -> Form {
    Form {
        video_codec: config.video_codec,
        acceleration: config.hardware_acceleration,
        vaapi_device: config.vaapi_device.clone(),
        quality: config.quality,
        audio_bitrate: config.audio_bitrate_kbps,
        tiers: sort_tiers(
            config
                .tiers
                .iter()
                .map(|tier| TierValues {
                    height: tier.height as f64,
                    max_fps: tier.max_fps as f64,
                    maxrate: tier.maxrate_kbps as f64,
                    codec: tier.codec,
                    og: tier.og,
                })
                .collect(),
        ),
    }
}

/// `sortTiers`: best first; a blank height or FPS sorts as zero, so a
/// half-filled row sinks to the bottom.
fn sort_tiers(mut tiers: Vec<TierValues>) -> Vec<TierValues> {
    let finite = |value: f64| if value.is_finite() { value } else { 0. };
    tiers.sort_by(|a, b| {
        finite(b.height)
            .total_cmp(&finite(a.height))
            .then(finite(b.max_fps).total_cmp(&finite(a.max_fps)))
    });
    tiers
}

/// `effectiveOgTierIndex`: the flagged tier, else the tallest; -1 when no
/// tier has a valid height.
fn effective_og_index(tiers: &[TierValues]) -> isize {
    if let Some(index) = tiers.iter().position(|tier| tier.og) {
        return index as isize;
    }
    let mut best: isize = -1;
    for (index, tier) in tiers.iter().enumerate() {
        if tier.height.is_finite() && (best < 0 || tier.height > tiers[best as usize].height) {
            best = index as isize;
        }
    }
    best
}

/// `deriveRenditionNames`: "<height>p", with the frame rate where a height
/// repeats and the codec where a name still does.
fn rendition_names(form: &Form) -> Vec<String> {
    let entries: Vec<(String, String, &str)> = form
        .tiers
        .iter()
        .map(|tier| {
            (
                tier.height.to_string(),
                tier.max_fps.to_string(),
                codec_key(tier.codec.unwrap_or(form.video_codec)),
            )
        })
        .collect();
    let mut rates: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (height, fps, _) in &entries {
        rates.entry(height).or_default().insert(fps);
    }
    let base = |height: &str, fps: &str| {
        if rates.get(height).map_or(0, HashSet::len) > 1 {
            format!("{height}p{fps}")
        } else {
            format!("{height}p")
        }
    };
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (height, fps, _) in &entries {
        *counts.entry(base(height, fps)).or_default() += 1;
    }
    entries
        .iter()
        .map(|(height, fps, codec)| {
            let name = base(height, fps);
            if counts[&name] > 1 {
                format!("{name}-{codec}")
            } else {
                name
            }
        })
        .collect()
}

fn find_probe(
    capabilities: &TranscodingCapabilities,
    codec: VideoCodec,
    acceleration: HardwareAcceleration,
) -> Option<&EncoderProbe> {
    capabilities
        .encoders
        .iter()
        .find(|probe| probe.codec == codec && probe.acceleration == acceleration)
}

/// `validateForm`.
fn validate(form: &Form, capabilities: Option<&TranscodingCapabilities>) -> Validation {
    let backend = acceleration_label(form.acceleration);
    let available = |codec: VideoCodec| {
        form.acceleration == HardwareAcceleration::None
            || capabilities.is_none_or(|capabilities| {
                find_probe(capabilities, codec, form.acceleration)
                    .is_some_and(|probe| probe.status == ProbeStatus::Ok)
            })
    };
    let mut rows: Vec<RowErrors> = form
        .tiers
        .iter()
        .map(|tier| RowErrors {
            height: (!int_in_range(tier.height, 144., 4320.) || tier.height % 2. != 0.)
                .then(|| t("Height must be an even number from 144 to 4320.")),
            max_fps: (!int_in_range(tier.max_fps, 1., 240.))
                .then(|| t("Max FPS must be from 1 to 240.")),
            maxrate: (!int_in_range(tier.maxrate, 100., 100000.))
                .then(|| t("Max bitrate must be from 100 to 100000 kbps.")),
            // A tier's own codec must work with the selected backend; the
            // default codec is the acceleration check's.
            codec: tier.codec.filter(|codec| !available(*codec)).map(|codec| {
                tf(
                    "{codec} isn't available with {backend} on this server.",
                    &[("codec", &codec_label(codec)), ("backend", &backend)],
                )
            }),
        })
        .collect();

    let key = |tier: &TierValues| format!("{}:{}:{:?}", tier.height, tier.max_fps, tier.codec);
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for tier in &form.tiers {
        if !tier.height.is_finite() || !tier.max_fps.is_finite() {
            continue;
        }
        if !seen.insert(key(tier)) {
            duplicates.insert(key(tier));
        }
    }
    for (tier, row) in form.tiers.iter().zip(&mut rows) {
        if duplicates.contains(&key(tier)) && row.height.is_none() {
            row.height = Some(t("Tiers must differ in height, max FPS, or codec."));
        }
    }

    let count_message = (form.tiers.is_empty() || form.tiers.len() > MAX_TIERS)
        .then(|| t("Keep between 1 and 6 rendition tiers."));
    let duplicate_message =
        (!duplicates.is_empty()).then(|| t("Tiers must differ in height, max FPS, or codec."));
    let acceleration_message = (!available(form.video_codec)).then(|| {
        tf(
            "The selected {backend} encoder isn't available for {codec} on this server.",
            &[
                ("backend", &backend),
                ("codec", &codec_label(form.video_codec)),
            ],
        )
    });
    let vaapi_message = (form.acceleration == HardwareAcceleration::Vaapi
        && form.vaapi_device.trim().is_empty())
    .then(|| t("Enter a VA-API render node path."));
    let rows_valid = rows.iter().all(|row| row.first().is_none());
    let valid = rows_valid
        && count_message.is_none()
        && duplicate_message.is_none()
        && acceleration_message.is_none()
        && vaapi_message.is_none();
    let first_row = rows.iter().find_map(|row| {
        row.height
            .clone()
            .or_else(|| row.max_fps.clone())
            .or_else(|| row.maxrate.clone())
    });
    let message = acceleration_message
        .or_else(|| vaapi_message.clone())
        .or_else(|| count_message.clone())
        .or_else(|| duplicate_message.clone())
        .or(first_row);
    Validation {
        rows,
        form_message: count_message.or(duplicate_message),
        vaapi_message,
        valid,
        message,
    }
}

fn int_in_range(value: f64, min: f64, max: f64) -> bool {
    value.fract() == 0. && value >= min && value <= max
}

/// `parseNumberInput`: blank is NaN.
fn parse_number(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

fn number_text(value: f64) -> String {
    if value.is_finite() {
        value.to_string()
    } else {
        String::new()
    }
}

/// `suggestMaxrateKbps`: interpolated between the common ladder points.
fn suggest_maxrate(height: f64) -> f64 {
    let clamp = |kbps: f64| kbps.round().clamp(100., 100000.);
    let (first_height, first_kbps) = MAXRATE_ANCHORS[0];
    if height <= first_height {
        return clamp(height / first_height * first_kbps);
    }
    match MAXRATE_ANCHORS
        .iter()
        .position(|(anchor, _)| *anchor >= height)
    {
        Some(upper) => {
            let (upper_height, upper_kbps) = MAXRATE_ANCHORS[upper];
            let (lower_height, lower_kbps) = MAXRATE_ANCHORS[upper - 1];
            let ratio = (height - lower_height) / (upper_height - lower_height);
            clamp(lower_kbps + ratio * (upper_kbps - lower_kbps))
        }
        None => {
            let (last_height, last_kbps) = MAXRATE_ANCHORS[4];
            let (prev_height, prev_kbps) = MAXRATE_ANCHORS[3];
            let slope = (last_kbps - prev_kbps) / (last_height - prev_height);
            clamp(last_kbps + (height - last_height) * slope)
        }
    }
}

fn next_tier_height(tiers: &[TierValues]) -> f64 {
    COMMON_TIER_HEIGHTS
        .into_iter()
        .find(|height| tiers.iter().all(|tier| tier.height != *height))
        .unwrap_or(720.)
}

/// `ffmpegBadgeLabel`.
fn ffmpeg_badge_label(capabilities: &TranscodingCapabilities) -> String {
    let version = capabilities.version.as_deref().and_then(|version| {
        let rest = version
            .get(..15)
            .filter(|head| head.eq_ignore_ascii_case("ffmpeg version "))?;
        let number = version[rest.len()..].split_whitespace().next()?;
        Some(
            number
                .strip_suffix("-jellyfin")
                .or_else(|| number.strip_suffix("-Jellyfin"))
                .unwrap_or(number),
        )
    });
    let flavor = if capabilities.jellyfin {
        t("Jellyfin FFmpeg")
    } else {
        t("FFmpeg")
    };
    match version {
        Some(version) => format!("{flavor} {version}"),
        None => flavor.to_string(),
    }
}

fn codec_key(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "h264",
        VideoCodec::Hevc => "hevc",
        VideoCodec::Av1 => "av1",
    }
}

/// `VIDEO_CODEC_LABELS`.
fn codec_label(codec: VideoCodec) -> SharedString {
    match codec {
        VideoCodec::H264 => t("H.264 (AVC)"),
        VideoCodec::Hevc => t("HEVC (H.265)"),
        VideoCodec::Av1 => t("AV1"),
    }
}

fn default_codec_label(codec: VideoCodec) -> SharedString {
    tf("Default ({codec})", &[("codec", &codec_label(codec))])
}

/// `HARDWARE_ACCELERATION_LABELS`.
fn acceleration_label(acceleration: HardwareAcceleration) -> SharedString {
    match acceleration {
        HardwareAcceleration::None => t("Software (CPU)"),
        HardwareAcceleration::Nvenc => t("NVIDIA NVENC"),
        HardwareAcceleration::Qsv => t("Intel Quick Sync"),
        HardwareAcceleration::Vaapi => t("VA-API"),
        HardwareAcceleration::Videotoolbox => t("Apple VideoToolbox"),
    }
}
