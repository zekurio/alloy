//! Settings › Administration › Upload limits (`AdminUploadLimitsPanel`): the
//! image limits (`UploadLimitsSettingsContent`) and the storage limits
//! (`StorageLimitsSettings`), two forms in the save bar.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{SaveBarForm, frame, pending, reset_button, resettable_input};
use crate::api::UploadLimits;
use crate::api::admin::{AdminConfig, LimitsConfig};
use crate::i18n::{t, tf};
use crate::settings::admin as admin_config;
use crate::settings::panel::{Row, sections, subsection, text};
use crate::settings::save::FormSnapshot;
use crate::ui::TextScale;
use crate::ui::controls::{Tone, callout, setting_rows};

const MIB: f64 = 1024. * 1024.;
const GIB: f64 = 1024. * MIB;
const UPLOAD_MAX_BYTES: u64 = 1024 * 1024 * 1024;
const UPLOAD_MAX_PIXELS: u64 = 256_000_000;
const UPLOAD_TTL_MIN_SEC: u64 = 60;
const UPLOAD_TTL_MAX_SEC: u64 = 24 * 60 * 60;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: f64 = 9_007_199_254_740_991.;

struct Field {
    key: &'static str,
    label: &'static str,
    description: &'static str,
    scale: f64,
    max: u64,
    value: fn(&UploadLimits) -> u64,
}

const FIELDS: [Field; 5] = [
    Field {
        key: "screenshotMaxBytes",
        label: "Screenshot size (MiB)",
        description: "Maximum size of an uploaded screenshot and its stored PNG.",
        scale: MIB,
        max: UPLOAD_MAX_BYTES,
        value: |limits| limits.screenshot_max_bytes,
    },
    Field {
        key: "screenshotMaxPixels",
        label: "Screenshot resolution (megapixels)",
        description: "Maximum width × height, including rotated screenshot edits.",
        scale: 1_000_000.,
        max: UPLOAD_MAX_PIXELS,
        value: |limits| limits.screenshot_max_pixels,
    },
    Field {
        key: "avatarMaxBytes",
        label: "Avatar size (MiB)",
        description: "Applies to uploaded avatars and avatars synced from sign-in providers.",
        scale: MIB,
        max: UPLOAD_MAX_BYTES,
        value: |limits| limits.avatar_max_bytes,
    },
    Field {
        key: "bannerMaxBytes",
        label: "Profile banner size (MiB)",
        description: "Maximum size of an uploaded profile banner.",
        scale: MIB,
        max: UPLOAD_MAX_BYTES,
        value: |limits| limits.banner_max_bytes,
    },
    Field {
        key: "gameAssetMaxBytes",
        label: "Game artwork size (MiB)",
        description: "Maximum size of each uploaded game cover, hero, logo, or icon.",
        scale: MIB,
        max: UPLOAD_MAX_BYTES,
        value: |limits| limits.game_asset_max_bytes,
    },
];

pub struct AdminUploadLimitsPanel {
    config: Option<Rc<AdminConfig>>,
    fields: Vec<Entity<InputState>>,
    quota: Entity<InputState>,
    ttl: Entity<InputState>,
    limits_form: SaveBarForm,
    storage_form: SaveBarForm,
    saving_limits: bool,
    saving_storage: bool,
    _subscriptions: Vec<Subscription>,
}

impl AdminUploadLimitsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields: Vec<_> = FIELDS
            .iter()
            .map(|_| cx.new(|cx| InputState::new(window, cx)))
            .collect();
        let quota = cx.new(|cx| InputState::new(window, cx).placeholder(t("Unlimited")));
        let ttl = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = fields
            .iter()
            .chain([&quota, &ttl])
            .map(|input| {
                cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        admin_config::load(cx);
        admin_config::observe(window, cx, Self::adopt);
        Self {
            config: None,
            fields,
            quota,
            ttl,
            limits_form: SaveBarForm::new("admin-upload-limits", cx),
            storage_form: SaveBarForm::new("admin-storage-limits", cx),
            saving_limits: false,
            saving_storage: false,
            _subscriptions: subscriptions,
        }
    }

    /// Takes over a loaded config, keeping either form's edits.
    fn adopt(&mut self, config: Rc<AdminConfig>, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.config.is_none();
        if first || !self.limits_dirty(cx) {
            self.reset_limits(&config.upload_limits, window, cx);
        }
        if first || !self.storage_dirty(cx) {
            self.reset_storage(&config.limits, window, cx);
        }
        self.config = Some(config);
        cx.notify();
    }

    fn reset_limits(&self, limits: &UploadLimits, window: &mut Window, cx: &mut Context<Self>) {
        for (field, input) in FIELDS.iter().zip(&self.fields) {
            let value = scaled((field.value)(limits), field.scale);
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn reset_storage(&self, limits: &LimitsConfig, window: &mut Window, cx: &mut Context<Self>) {
        let (quota, ttl) = storage_draft(limits);
        self.quota
            .update(cx, |input, cx| input.set_value(quota, window, cx));
        self.ttl
            .update(cx, |input, cx| input.set_value(ttl, window, cx));
    }

    /// `limitsFromDraft`: each field in bytes or pixels; `None` where the
    /// text isn't a number.
    fn draft_limits(&self, cx: &App) -> Vec<Option<f64>> {
        FIELDS
            .iter()
            .zip(&self.fields)
            .map(|(field, input)| {
                number(&input.read(cx).value()).map(|value| (value * field.scale).round())
            })
            .collect()
    }

    fn limits_dirty(&self, cx: &App) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        FIELDS
            .iter()
            .zip(self.draft_limits(cx))
            .any(|(field, value)| value != Some((field.value)(&config.upload_limits) as f64))
    }

    /// `limitsFromStorageDraft`: an empty quota means unlimited.
    fn draft_storage(&self, cx: &App) -> (Option<Option<f64>>, Option<f64>) {
        let quota = self.quota.read(cx).value().trim().to_owned();
        let quota = if quota.is_empty() {
            Some(None)
        } else {
            number(&quota).map(|gib| Some((gib * GIB).round()))
        };
        let ttl = number(&self.ttl.read(cx).value()).map(|minutes| (minutes * 60.).round());
        (quota, ttl)
    }

    fn storage_dirty(&self, cx: &App) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        let (quota, ttl) = self.draft_storage(cx);
        quota
            != Some(
                config
                    .limits
                    .default_storage_quota_bytes
                    .map(|bytes| bytes as f64),
            )
            || ttl != Some(config.limits.upload_ttl_sec as f64)
    }

    fn save_limits(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let draft = self.draft_limits(cx);
        let mut body = Map::new();
        for (field, value) in FIELDS.iter().zip(&draft) {
            match value.filter(|value| valid_limit(*value, field.max)) {
                Some(value) => body.insert(field.key.into(), json!(value as u64)),
                None => {
                    return Task::ready(Err(
                        t("Fix the invalid settings before saving.").to_string()
                    ));
                }
            };
        }
        self.saving_limits = true;
        cx.notify();
        let task = admin_config::save(Method::PUT, "upload-limits", Value::Object(body), false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving_limits = false;
                if let Ok(config) = &result {
                    this.reset_limits(&config.upload_limits, window, cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn save_storage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (Some(quota), Some(ttl)) = self.draft_storage(cx) else {
            return Task::ready(Err(t("Fix the invalid settings before saving.").to_string()));
        };
        if !valid_storage(quota, ttl) {
            return Task::ready(Err(t("Fix the invalid settings before saving.").to_string()));
        }
        self.saving_storage = true;
        cx.notify();
        let body = json!({
            "defaultStorageQuotaBytes": quota.map(|bytes| bytes as u64),
            "uploadTtlSec": ttl as u64,
        });
        let task = admin_config::save(Method::PUT, "limits", body, false, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving_storage = false;
                if let Ok(config) = &result {
                    this.reset_storage(&config.limits, window, cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn discard_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(config) = self.config.clone() {
            self.reset_limits(&config.upload_limits, window, cx);
        }
    }

    fn discard_storage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(config) = self.config.clone() {
            self.reset_storage(&config.limits, window, cx);
        }
    }

    fn limit_rows(
        &self,
        config: &AdminConfig,
        range: std::ops::Range<usize>,
        draft: &[Option<f64>],
        cx: &App,
    ) -> Div {
        let defaults = &config.defaults.upload_limits;
        setting_rows(
            range.map(|index| {
                let field = &FIELDS[index];
                let input = self.fields[index].clone();
                let default = (field.value)(defaults);
                let label = scaled(default, field.scale);
                let value = draft[index];
                let reset_label = label.clone();
                Row::new(t(field.label))
                    .label()
                    .description(t(field.description))
                    .control(
                        div().w_32().child(
                            resettable_input(
                                &self.fields[index],
                                reset_button(
                                    ("upload-limit-reset", index),
                                    value != Some(default as f64),
                                    &label,
                                    self.saving_limits,
                                    move |window, cx| {
                                        input.update(cx, |input, cx| {
                                            input.set_value(reset_label.clone(), window, cx)
                                        })
                                    },
                                ),
                            )
                            .disabled(self.saving_limits)
                            .invalid(!value.is_some_and(|value| valid_limit(value, field.max))),
                        ),
                    )
                    .into_any_element()
            }),
            cx,
        )
    }

    /// `StorageLimitsSettings`.
    fn storage(&self, config: &AdminConfig, cx: &App) -> Div {
        let defaults = &config.defaults.limits;
        let (quota, ttl) = self.draft_storage(cx);
        let valid = matches!((quota, ttl), (Some(quota), Some(ttl)) if valid_storage(quota, ttl));
        let (default_quota, default_ttl) = storage_draft(defaults);
        let quota_input = self.quota.clone();
        let ttl_input = self.ttl.clone();
        subsection(
            t("Storage & uploads"),
            text(t("Applies to accounts created from now on and to upload links issued after saving.")),
            None,
            cx,
        )
        .child(setting_rows(
            [
                Row::new(t("Default storage quota (GiB)")).label()
                    .description(t(
                        "Storage each new account starts with. Leave empty for unlimited; admins can change it per user.",
                    ))
                    .control(
                        div().w_32().child(
                            resettable_input(
                                &self.quota,
                                reset_button(
                                    "storage-quota-reset",
                                    quota != Some(defaults.default_storage_quota_bytes.map(|bytes| bytes as f64)),
                                    &quota_label(defaults.default_storage_quota_bytes),
                                    self.saving_storage,
                                    move |window, cx| {
                                        quota_input
                                            .update(cx, |input, cx| input.set_value(default_quota.clone(), window, cx))
                                    },
                                ),
                            )
                            .disabled(self.saving_storage),
                        ),
                    )
                    .into_any_element(),
                Row::new(t("Upload link lifetime (minutes)")).label()
                    .description(t("How long a clip upload has to finish before its upload link expires."))
                    .control(
                        div().w_32().child(
                            resettable_input(
                                &self.ttl,
                                reset_button(
                                    "upload-ttl-reset",
                                    ttl != Some(defaults.upload_ttl_sec as f64),
                                    &scaled(defaults.upload_ttl_sec, 60.),
                                    self.saving_storage,
                                    move |window, cx| {
                                        ttl_input.update(cx, |input, cx| input.set_value(default_ttl.clone(), window, cx))
                                    },
                                ),
                            )
                            .disabled(self.saving_storage)
                            .invalid(!valid),
                        ),
                    )
                    .into_any_element(),
            ],
            cx,
        ))
        .when(!valid, |this| {
            this.child(
                callout(
                    Tone::Danger,
                    None,
                    div().fs_xs().child(tf(
                        "Enter a positive quota, or leave it empty, and an upload link lifetime from {min} to {max} minutes.",
                        &[("min", &(UPLOAD_TTL_MIN_SEC / 60)), ("max", &(UPLOAD_TTL_MAX_SEC / 60))],
                    )),
                    cx,
                )
                .mt_3(),
            )
        })
    }
}

impl Render for AdminUploadLimitsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(config) = self.config.clone() else {
            return pending(cx);
        };
        let draft = self.draft_limits(cx);
        let limits_valid = FIELDS
            .iter()
            .zip(&draft)
            .all(|(field, value)| value.is_some_and(|value| valid_limit(value, field.max)));
        let (quota, ttl) = self.draft_storage(cx);
        let storage_valid =
            matches!((quota, ttl), (Some(quota), Some(ttl)) if valid_storage(quota, ttl));
        let limits = FormSnapshot {
            dirty: self.limits_dirty(cx),
            saving: self.saving_limits,
            valid: limits_valid,
        };
        let storage = FormSnapshot {
            dirty: self.storage_dirty(cx),
            saving: self.saving_storage,
            valid: storage_valid,
        };
        self.limits_form
            .sync(limits, Self::save_limits, Self::discard_limits, cx);
        self.storage_form
            .sync(storage, Self::save_storage, Self::discard_storage, cx);
        frame(
            sections()
                .child(
                    subsection(
                        t("Screenshots"),
                        text(t(
                            "Changes apply immediately to new uploads, screenshot edits, and queued screenshots when processing starts.",
                        )),
                        None,
                        cx,
                    )
                    .child(self.limit_rows(&config, 0..2, &draft, cx)),
                )
                .child(
                    subsection(
                        t("Profile images & artwork"),
                        text(t(
                            "File size limits before resizing. These images also have a 24-megapixel decoding limit.",
                        )),
                        None,
                        cx,
                    )
                    .child(self.limit_rows(&config, 2..5, &draft, cx)),
                )
                .when(!limits_valid, |this| {
                    this.child(callout(
                        Tone::Danger,
                        None,
                        div().fs_xs().child(tf(
                            "Enter positive limits up to {size} MiB or {pixels} megapixels.",
                            &[
                                ("size", &(UPLOAD_MAX_BYTES as f64 / MIB)),
                                ("pixels", &(UPLOAD_MAX_PIXELS / 1_000_000)),
                            ],
                        )),
                        cx,
                    ))
                })
                .child(self.storage(&config, cx)),
            cx,
        )
    }
}

/// `Number(text)`: blank text is zero.
fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0.);
    }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// A stored value in the field's unit, as JavaScript prints it.
fn scaled(value: u64, scale: f64) -> String {
    (value as f64 / scale).to_string()
}

fn valid_limit(value: f64, max: u64) -> bool {
    value > 0. && value <= max as f64
}

/// `LimitsConfigSchema`.
fn valid_storage(quota: Option<f64>, ttl: f64) -> bool {
    quota.is_none_or(|bytes| bytes > 0. && bytes <= MAX_SAFE)
        && (UPLOAD_TTL_MIN_SEC as f64..=UPLOAD_TTL_MAX_SEC as f64).contains(&ttl)
}

fn storage_draft(limits: &LimitsConfig) -> (String, String) {
    (
        limits
            .default_storage_quota_bytes
            .map(|bytes| scaled(bytes, GIB))
            .unwrap_or_default(),
        scaled(limits.upload_ttl_sec, 60.),
    )
}

fn quota_label(bytes: Option<u64>) -> String {
    match bytes {
        None => t("Unlimited").to_string(),
        Some(bytes) => tf("{size} GiB", &[("size", &scaled(bytes, GIB))]).to_string(),
    }
}
