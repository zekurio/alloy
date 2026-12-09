//! Remote images and blurhash placeholders. GPUI's platform has no HTTP
//! client, so images download here (with the session cookie for the
//! server's own assets) and reach `img()` as encoded bytes GPUI decodes once.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use gpui_kit::{App, Global, Image, ImageFormat, RenderImage};
use smallvec::smallvec;

use crate::api::Api;
use crate::runtime;

enum Slot {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

enum BlurredSlot {
    Pending,
    Ready(Arc<RenderImage>),
    Failed,
}

#[derive(Default)]
struct ImageCache {
    api: Option<Api>,
    slots: HashMap<String, Slot>,
    blurred: HashMap<String, BlurredSlot>,
    blurhashes: HashMap<String, Option<Arc<RenderImage>>>,
    /// Arrivals since the last repaint, so a page of thumbnails repaints in
    /// a few batches rather than once per image.
    repaint_scheduled: bool,
}

impl Global for ImageCache {}

/// Points image requests at a server, so its assets carry the session.
pub fn set_api(api: Option<Api>, cx: &mut App) {
    let cache = cx.default_global::<ImageCache>();
    cache.api = api;
    cache.slots.clear();
    cache.blurred.clear();
}

/// The image at `url`, once downloaded. The first call starts the download;
/// windows repaint when it lands.
pub fn remote(url: &str, cx: &mut App) -> Option<Arc<Image>> {
    let cache = cx.default_global::<ImageCache>();
    match cache.slots.get(url) {
        Some(Slot::Ready(image)) => return Some(image.clone()),
        Some(Slot::Loading | Slot::Failed) => return None,
        None => {}
    }
    cache.slots.insert(url.to_owned(), Slot::Loading);
    let api = cache.api.clone();
    let key = url.to_owned();
    let download = runtime::io(fetch(api, url.to_owned()));
    cx.spawn(async move |cx| {
        let result = download.await;
        cx.update(|cx| {
            let cache = cx.default_global::<ImageCache>();
            let slot = match result {
                Ok(image) => Slot::Ready(Arc::new(image)),
                Err(error) => {
                    log::debug!("Image failed: {error:#}");
                    Slot::Failed
                }
            };
            cache.slots.insert(key, slot);
            schedule_repaint(cx);
        });
    })
    .detach();
    None
}

/// A soft blurred version of a downloaded image at `url`, cached for ambient
/// backdrops behind contained banners. Returns once `remote(url)` has landed
/// and the background blur finishes.
pub fn remote_blurred(url: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let image = {
        let cache = cx.default_global::<ImageCache>();
        match cache.blurred.get(url) {
            Some(BlurredSlot::Ready(image)) => return Some(image.clone()),
            Some(BlurredSlot::Pending | BlurredSlot::Failed) => return None,
            None => {}
        }
        match cache.slots.get(url) {
            Some(Slot::Ready(image)) => {
                cache.blurred.insert(url.to_owned(), BlurredSlot::Pending);
                image.clone()
            }
            _ => return None,
        }
    };
    let key = url.to_owned();
    let work = cx
        .background_executor()
        .spawn(async move { blur_encoded(image.bytes()) });
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| {
            let cache = cx.default_global::<ImageCache>();
            let slot = match result {
                Some(image) => BlurredSlot::Ready(image),
                None => BlurredSlot::Failed,
            };
            cache.blurred.insert(key, slot);
            schedule_repaint(cx);
        });
    })
    .detach();
    None
}

fn blur_encoded(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let small = decoded.resize(128, 128, image::imageops::FilterType::Triangle);
    let blurred = image::imageops::blur(&small.to_rgba8(), 6.0);
    render_image(blurred.width(), blurred.height(), blurred.into_raw())
}

/// Whether `url` failed to download.
pub fn failed(url: &str, cx: &App) -> bool {
    cx.try_global::<ImageCache>()
        .is_some_and(|cache| matches!(cache.slots.get(url), Some(Slot::Failed)))
}

fn schedule_repaint(cx: &mut App) {
    let cache = cx.default_global::<ImageCache>();
    if cache.repaint_scheduled {
        return;
    }
    cache.repaint_scheduled = true;
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(16))
            .await;
        cx.update(|cx| {
            cx.default_global::<ImageCache>().repaint_scheduled = false;
            cx.refresh_windows();
        });
    })
    .detach();
}

async fn fetch(api: Option<Api>, url: String) -> Result<Image> {
    let request = match &api {
        // The server's own assets need the session cookie.
        Some(api) if url.starts_with(api.origin_string().as_str()) => {
            let path = &url[api.origin_string().len()..];
            api.request(reqwest::Method::GET, path)
        }
        Some(api) => api.http().get(&url),
        None => reqwest::Client::new().get(&url),
    };
    let response = request.send().await?.error_for_status()?;
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or("").trim().to_owned())
        .unwrap_or_default();
    let bytes = response.bytes().await?.to_vec();
    // The bytes decide, since CDNs label icons inconsistently; the header
    // only matters for SVG, which has no signature.
    let format = sniff(&bytes)
        .or_else(|| from_mime_type(&mime))
        .ok_or_else(|| anyhow!("unknown image type {mime:?}"))?;
    Ok(Image::from_bytes(format, bytes))
}

/// The format of a raster image from its signature, for those GPUI decodes.
fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    Some(match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        image::ImageFormat::Pnm => ImageFormat::Pnm,
        _ => return None,
    })
}

/// GPUI knows one MIME type per format; icons also go by these.
fn from_mime_type(mime: &str) -> Option<ImageFormat> {
    match mime {
        "image/x-icon" | "image/vnd.microsoft.icon" => Some(ImageFormat::Ico),
        _ => ImageFormat::from_mime_type(mime),
    }
}

/// A blurhash decoded into a small image, cached by hash.
pub fn blurhash(hash: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let cache = cx.default_global::<ImageCache>();
    if let Some(image) = cache.blurhashes.get(hash) {
        return image.clone();
    }
    let image = decode_blurhash(hash, 32, 18).map(Arc::new);
    cache.blurhashes.insert(hash.to_owned(), image.clone());
    image
}

fn decode_blurhash(hash: &str, width: u32, height: u32) -> Option<RenderImage> {
    let mut pixels = blurhash::decode(hash, width, height, 1.0).ok()?;
    // GPUI's render images are BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(RenderImage::new(smallvec![image::Frame::new(buffer)]))
}

/// Turns RGBA pixels into a GPUI image.
pub fn render_image(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Arc<RenderImage>> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, rgba)?;
    Some(Arc::new(RenderImage::new(smallvec![image::Frame::new(
        buffer
    )])))
}
