//! The clip's media (`ClipPlayer`): the video player with the clip's
//! qualities, the screenshot, or the poster with the encode state while the
//! clip has nothing to play yet.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::ClipViewer;
use crate::api::{Api, Clip, ClipStatus, Rendition, ThumbWidth};
use crate::app::AppState;
use crate::i18n::t;
use crate::images;
use crate::player::{
    PlayThresholdReached, PlayerEvent, PlayerOptions, PlayerQuality, PlayerSource, VideoPlayer,
};
use crate::ui::controls::progress;
use crate::ui::toast::{Kind, Toast};
use crate::ui::{Button, TextScale, remote_image};

/// Rendition names are resolution tiers ("1080p60"), so this never collides.
const SOURCE_QUALITY_ID: &str = "source";

enum MediaKind {
    Screenshot,
    Video,
    /// Nothing playable yet: processing, or failed.
    Pending,
}

fn media_kind(clip: &Clip) -> MediaKind {
    let content_type = clip.playback_content_type.as_deref();
    if content_type.is_some_and(|kind| kind.starts_with("image/"))
        && clip.status == ClipStatus::Ready
    {
        MediaKind::Screenshot
    } else if content_type.is_some() || !clip.renditions.is_empty() {
        MediaKind::Video
    } else {
        MediaKind::Pending
    }
}

/// The source, then the renditions tallest and smoothest first; each request
/// carries the session cookie, since the media is on the server.
fn qualities(clip: &Clip, api: &Api) -> Vec<PlayerQuality> {
    let cookie = api.cookie();
    let source = |url: String| match &cookie {
        Some(cookie) => PlayerSource::url(url).header("Cookie", cookie.clone()),
        None => PlayerSource::url(url),
    };
    let mut renditions: Vec<&Rendition> = clip.renditions.iter().collect();
    renditions.sort_by(|a, b| b.height.cmp(&a.height).then(b.fps.total_cmp(&a.fps)));
    std::iter::once(PlayerQuality {
        id: SOURCE_QUALITY_ID.to_owned(),
        label: t("Source"),
        source: source(api.clip_source_url(clip)),
    })
    .chain(renditions.into_iter().map(|rendition| PlayerQuality {
        id: rendition.name.clone(),
        label: rendition_label(rendition, &clip.renditions).into(),
        source: source(api.clip_rendition_url(clip, rendition)),
    }))
    .collect()
}

/// `1080p60fps`, plus the codec when another tier ties on both
/// (`renditionQualityLabel`).
fn rendition_label(rendition: &Rendition, all: &[Rendition]) -> String {
    let label = format!("{}p{}fps", rendition.height, rendition.fps);
    let tie = all.iter().any(|other| {
        other.name != rendition.name
            && other.height == rendition.height
            && other.fps == rendition.fps
    });
    match tie.then(|| codec_label(&rendition.codecs)).flatten() {
        Some(codec) => format!("{label} ({codec})"),
        None => label,
    }
}

fn codec_label(codecs: &str) -> Option<String> {
    let codec = codecs
        .split(',')
        .map(|codec| codec.trim().to_lowercase())
        .find(|codec| !codec.starts_with("mp4a."))?;
    Some(
        if codec.starts_with("avc1.") {
            "H.264"
        } else if codec.starts_with("hvc1.") || codec.starts_with("hev1.") {
            "HEVC"
        } else if codec.starts_with("av01.") {
            "AV1"
        } else {
            return Some(codec.to_uppercase());
        }
        .to_owned(),
    )
}

/// What the processing state says (`encodeStageLabel`).
fn stage_label(stage: Option<&str>) -> SharedString {
    match stage {
        Some("downloading") => t("Downloading"),
        Some("encoding") => t("Encoding"),
        Some("finalizing") => t("Finalizing"),
        _ => t("Processing"),
    }
}

impl ClipViewer {
    fn poster(&self, api: &Api) -> Option<String> {
        self.clip
            .thumb_key
            .as_ref()
            .map(|_| api.clip_thumbnail_url(&self.clip, ThumbWidth::W1280))
    }

    /// Gives the player this clip's media, or drops it when the clip has no
    /// video to play. A re-trim or republish under the same id is new media.
    pub(super) fn sync_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if !matches!(media_kind(&self.clip), MediaKind::Video) {
            self.player = None;
            self.media_key = None;
            return;
        }
        let qualities = qualities(&self.clip, &api);
        let key = qualities
            .iter()
            .map(|quality| quality.source.url.as_str())
            .collect::<Vec<_>>()
            .join("|");
        if self.media_key.as_ref() == Some(&key) {
            return;
        }
        self.media_key = Some(key);
        let source = qualities[0].source.clone();
        let options = PlayerOptions {
            controls: true,
            autoplay: true,
            poster: self.poster(&api),
            poster_blurhash: self.clip.thumb_blur_hash.clone(),
            duration_hint: self
                .clip
                .duration_ms
                .filter(|duration| *duration > 0)
                .map(|duration| duration as f64 / 1000.),
            report_errors: true,
            ..PlayerOptions::default()
        };
        let selected = Some(SOURCE_QUALITY_ID.to_owned());
        if let Some(player) = &self.player {
            player.update(cx, |player, cx| {
                player.set_source(source, options, cx);
                player.set_qualities(qualities, selected, cx);
            });
            return;
        }
        let player = cx.new(|cx| {
            let mut player = VideoPlayer::new(source, options, window, cx);
            player.set_horizontal_seek_shortcuts(false);
            player.set_qualities(qualities, selected, cx);
            player
        });
        self.player_events = vec![
            cx.subscribe(&player, |this, _, _: &PlayThresholdReached, cx| {
                this.record_view(cx)
            }),
            // One toast per clip, held for 10 s (`handlePlaybackError`).
            cx.subscribe(&player, |this, _, event: &PlayerEvent, cx| {
                if let PlayerEvent::Error(message) = event {
                    Toast::new(Kind::Error, message.clone())
                        .key(format!("clip-playback-{}", this.clip.id))
                        .duration(Duration::from_secs(10))
                        .show(cx);
                }
            }),
        ];
        self.player = Some(player);
    }

    /// The media column's content.
    pub(super) fn media(&mut self, media_height: f32, cx: &mut Context<Self>) -> AnyElement {
        match media_kind(&self.clip) {
            MediaKind::Video => match &self.player {
                Some(player) => div()
                    .relative()
                    .w_full()
                    .aspect_ratio(16. / 9.)
                    .child(player.clone())
                    .into_any_element(),
                None => div().into_any_element(),
            },
            MediaKind::Screenshot => self.screenshot(media_height, cx),
            MediaKind::Pending => self.pending(cx),
        }
    }

    /// `ScreenshotPlayer`: the image, fitted; loading it counts as a view.
    fn screenshot(&mut self, media_height: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(api) = AppState::api(cx) else {
            return div().into_any_element();
        };
        let url = api.clip_source_url(&self.clip);
        if images::failed(&url, cx) {
            return div()
                .w_full()
                .h(px(media_height))
                .p(px(16.))
                .text_color(white())
                .child(t("Couldn't load screenshot"))
                .into_any_element();
        }
        let image = images::remote(&url, cx);
        if image.is_some() {
            self.record_view(cx);
        }
        div()
            .relative()
            .w_full()
            .h(px(media_height))
            .when_some(image, |this, image| {
                this.child(img(image).size_full().object_fit(ObjectFit::Contain))
            })
            .into_any_element()
    }

    /// The poster under the encode progress, or the failure and Retry for
    /// those who manage the clip.
    fn pending(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let clip = &self.clip;
        let poster = AppState::api(cx).and_then(|api| self.poster(&api));
        let failed = clip.status == ClipStatus::Failed;
        let can_retry = AppState::is_admin(cx)
            || AppState::user(cx).is_some_and(|user| user.id == clip.author_id);
        let retrying = self.details.re_encoding;
        let progress_value = clip.encode_progress.round();
        let mut label = stage_label(clip.encode_stage.as_deref()).to_string();
        if progress_value > 0. {
            label.push_str(&format!(" · {progress_value}%"));
        }
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .w_full()
            .max_w(px(320.))
            .px(px(24.))
            .fs_sm()
            .map(|this| {
                if failed {
                    this.child(
                        div().text_color(white().opacity(0.85)).child(
                            clip.failure_reason
                                .clone()
                                .unwrap_or_else(|| t("Playback unavailable.").to_string()),
                        ),
                    )
                    .when(can_retry, |this| {
                        this.child(
                            Button::new("clip-retry")
                                .secondary()
                                .small()
                                .icon("refresh-cw")
                                .label(if retrying {
                                    t("Retrying…")
                                } else {
                                    t("Retry")
                                })
                                .disabled(retrying)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.re_encode(window, cx)),
                                ),
                        )
                    })
                } else {
                    this.child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(white().opacity(0.9))
                            .child(label),
                    )
                    .child(progress(progress_value / 100., cx))
                }
            });
        div()
            .relative()
            .w_full()
            .aspect_ratio(16. / 9.)
            .overflow_hidden()
            .child(remote_image(
                poster.as_deref(),
                clip.thumb_blur_hash.as_deref(),
                ObjectFit::Contain,
                0.,
                cx,
            ))
            .child(div().absolute().inset_0().bg(black().opacity(0.45)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(content),
            )
            .into_any_element()
    }
}
