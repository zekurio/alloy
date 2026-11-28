//! Audio waveforms for the trim bar (`useMediaWaveform`, `WaveformCanvas`):
//! ffmpeg decodes the source's audio once, the peaks are cached by source
//! version, and a canvas paints them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use gpui_kit::*;

use crate::api::Api;
use crate::app::AppState;
use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;

/// Number of min/max pairs kept for one source.
const PEAK_COUNT: usize = 1_200;
const NORMALIZATION_PERCENTILE: f32 = 0.98;
/// Decoding rate: enough for a 1200-bucket envelope of any clip length.
const SAMPLE_RATE: u32 = 8_000;
/// Peaks carry the strip; the centre line only suggests the zero crossing.
const PEAK_ALPHA: f32 = 0.78;
const LINE_ALPHA: f32 = 0.22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveformStatus {
    Loading,
    Ready,
    /// The source has no audio.
    Empty,
    Error,
}

/// Where the audio comes from.
#[derive(Clone, Debug)]
pub enum WaveformSource {
    /// A capture on this device.
    File(PathBuf),
    /// A clip's waveform file on the server: clip id and waveform version.
    Server { clip_id: String, version: String },
}

#[derive(Clone)]
pub struct Waveform {
    pub status: WaveformStatus,
    /// Min/max pairs, normalized to -1..1.
    pub peaks: Arc<Vec<f32>>,
}

impl Waveform {
    fn status(status: WaveformStatus) -> Self {
        Self {
            status,
            peaks: Arc::default(),
        }
    }
}

#[derive(Default)]
struct WaveformCache(HashMap<String, Waveform>);

impl Global for WaveformCache {}

/// The waveform for `source` (optionally the `range` of it, in ms), loading
/// it on first use. `key` names the source's bytes, so a changed file
/// decodes again.
pub fn waveform(
    source: WaveformSource,
    key: String,
    range: Option<(u64, u64)>,
    cx: &mut App,
) -> Waveform {
    let key = match range {
        Some((start, end)) => format!("{key}:{start}-{end}"),
        None => format!("{key}:full"),
    };
    if let Some(found) = cx.default_global::<WaveformCache>().0.get(&key) {
        return found.clone();
    }
    let loading = Waveform::status(WaveformStatus::Loading);
    cx.global_mut::<WaveformCache>()
        .0
        .insert(key.clone(), loading.clone());
    let ffmpeg = media_tool("ffmpeg", cx);
    let cache = AppState::get(cx).paths.cache.clone();
    let api = AppState::api(cx);
    let task = runtime::io(async move { load(source, range, ffmpeg, cache, api).await });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let waveform = match result {
                Ok(Some(peaks)) => Waveform {
                    status: WaveformStatus::Ready,
                    peaks: Arc::new(peaks),
                },
                Ok(None) => Waveform::status(WaveformStatus::Empty),
                Err(error) => {
                    log::warn!("Could not decode the waveform: {error:#}");
                    Waveform::status(WaveformStatus::Error)
                }
            };
            cx.default_global::<WaveformCache>().0.insert(key, waveform);
            cx.refresh_windows();
        });
    })
    .detach();
    loading
}

/// The media tool the capture runtime uses: `ALLOY_FFMPEG`, the bundled
/// build, or the system's.
fn media_tool(name: &str, cx: &App) -> PathBuf {
    if let Some(path) = std::env::var_os(format!("ALLOY_{}", name.to_uppercase())) {
        return path.into();
    }
    let bundled = AppState::get(cx)
        .paths
        .native_root
        .join("ffmpeg")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if cfg!(windows) || bundled.is_file() {
        bundled
    } else {
        name.into()
    }
}

async fn load(
    source: WaveformSource,
    range: Option<(u64, u64)>,
    ffmpeg: PathBuf,
    cache: PathBuf,
    api: Option<Api>,
) -> Result<Option<Vec<f32>>> {
    match source {
        WaveformSource::File(path) => decode(&ffmpeg, &path, range).await,
        WaveformSource::Server { clip_id, version } => {
            let api = api.context("not signed in")?;
            let bytes = api.clip_waveform(&clip_id, &version).await?;
            // The mp4 demuxer needs to seek, so the audio goes through a
            // file rather than a pipe.
            let path = cache.join(format!("waveform-{}.m4a", uuid::Uuid::new_v4()));
            tokio::fs::write(&path, bytes).await?;
            let result = decode(&ffmpeg, &path, range).await;
            let _ = tokio::fs::remove_file(&path).await;
            result
        }
    }
}

/// Decodes the audio to mono samples and folds them into peaks; None when
/// the source has no audio track.
async fn decode(ffmpeg: &Path, path: &Path, range: Option<(u64, u64)>) -> Result<Option<Vec<f32>>> {
    let mut command = std::process::Command::new(ffmpeg);
    command.args(["-nostdin", "-v", "error"]);
    if let Some((start, end)) = range {
        command
            .arg("-ss")
            .arg(format!("{:.3}", start as f64 / 1000.))
            .arg("-t")
            .arg(format!("{:.3}", end.saturating_sub(start) as f64 / 1000.));
    }
    command
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0?", "-vn", "-ac", "1", "-ar"])
        .arg(SAMPLE_RATE.to_string())
        .args(["-f", "f32le", "-"]);
    let output = tokio::task::spawn_blocking(move || command.output())
        .await?
        .context("could not run ffmpeg")?;
    if !output.status.success() {
        bail!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let samples: Vec<f32> = output
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    if samples.is_empty() {
        return Ok(None);
    }
    Ok(Some(peaks(&samples)))
}

/// Min/max per bucket, scaled so the 98th percentile reaches 0.92.
fn peaks(samples: &[f32]) -> Vec<f32> {
    let mut minima = vec![1f32; PEAK_COUNT];
    let mut maxima = vec![-1f32; PEAK_COUNT];
    for (index, sample) in samples.iter().enumerate() {
        let bucket = index * PEAK_COUNT / samples.len();
        minima[bucket] = minima[bucket].min(*sample);
        maxima[bucket] = maxima[bucket].max(*sample);
    }
    let mut peaks = Vec::with_capacity(PEAK_COUNT * 2);
    let mut amplitudes = Vec::with_capacity(PEAK_COUNT);
    for (minimum, maximum) in minima.into_iter().zip(maxima) {
        let minimum = if minimum == 1. { 0. } else { minimum };
        let maximum = if maximum == -1. { 0. } else { maximum };
        peaks.extend([minimum, maximum]);
        let amplitude = minimum.abs().max(maximum.abs());
        if amplitude > 0. {
            amplitudes.push(amplitude);
        }
    }
    amplitudes.sort_by(f32::total_cmp);
    let reference = amplitudes
        .get(((amplitudes.len().max(1) - 1) as f32 * NORMALIZATION_PERCENTILE) as usize)
        .copied()
        .unwrap_or(0.);
    let gain = if reference > 0. { 0.92 / reference } else { 1. };
    peaks
        .into_iter()
        .map(|peak| {
            let scaled = peak * gain;
            if scaled.is_finite() {
                scaled.clamp(-1., 1.)
            } else {
                0.
            }
        })
        .collect()
}

/// Paints the peaks across the element in the foreground color
/// (`WaveformCanvas`), with the status label over it (`WaveformStatus`).
pub fn waveform_canvas(waveform: &Waveform, cx: &App) -> Div {
    let p = cx.palette().clone();
    let ink = p.foreground;
    let ready = waveform.status == WaveformStatus::Ready;
    let peaks = waveform.peaks.clone();
    let label = match waveform.status {
        WaveformStatus::Ready => None,
        WaveformStatus::Loading => Some(t("Loading…")),
        _ => Some(t("Unavailable")),
    };
    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if !ready {
                        return;
                    }
                    let width = f32::from(bounds.size.width);
                    let height = f32::from(bounds.size.height);
                    let middle = height / 2.;
                    window.paint_quad(fill(
                        Bounds::new(
                            bounds.origin + point(px(0.), px(middle)),
                            size(bounds.size.width, px(1.)),
                        ),
                        ink.opacity(LINE_ALPHA),
                    ));
                    let count = peaks.len() / 2;
                    if count == 0 {
                        return;
                    }
                    let half = (middle - 3.).max(1.);
                    let color = ink.opacity(PEAK_ALPHA);
                    for index in 0..count {
                        let x = index as f32 / count as f32 * width;
                        let next = (index + 1) as f32 / count as f32 * width;
                        let top = peaks[index * 2 + 1].clamp(0., 1.) * half;
                        let bottom = (-peaks[index * 2]).clamp(0., 1.) * half;
                        window.paint_quad(fill(
                            Bounds::new(
                                bounds.origin + point(px(x), px(middle - top)),
                                size(px((next - x).max(1.)), px((top + bottom).max(1.))),
                            ),
                            color,
                        ));
                    }
                },
            )
            .size_full(),
        )
        .children(label.map(|label| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.foreground_faint)
                .child(label.to_uppercase())
        }))
}
