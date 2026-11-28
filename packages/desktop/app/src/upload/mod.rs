//! Uploading (`UploadCenter`, `GlobalUploadControl`, the upload flow and
//! queue): import a file into the library, and watch uploads, encodes, and
//! downloads. The upload center is the round button at the bottom right of
//! every page.

mod center;
mod import;
pub mod queue;

use std::path::PathBuf;
use std::pin::Pin;

use gpui_kit::*;

use self::queue::{QueueItem, UploadQueue};
use crate::api::{Api, Privacy, segment};

/// A file ready to upload (`PublishPayload`).
#[derive(Clone, Debug)]
pub struct PublishPayload {
    /// A file in the app cache is the queue's from here on: it deletes it
    /// once the upload is done, cancelled, or dismissed.
    pub file: PathBuf,
    /// The server-accepted MIME type (`video/mp4`, `image/png`, …).
    pub content_type: String,
    pub title: String,
    pub description: Option<String>,
    pub game_id: Option<String>,
    pub privacy: Privacy,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub size_bytes: u64,
    /// The kept range in the file's timeline, when the server should cut.
    pub trim: Option<(u64, u64)>,
    pub mentioned_user_ids: Vec<String>,
    /// Bare, canonical hashtags.
    pub tags: Vec<String>,
    /// The desktop library capture this was published from.
    pub local_capture_id: Option<String>,
    /// The range of the local capture this upload contains (start, duration).
    pub local_clip_source: Option<(u64, u64)>,
}

pub type PrepareFuture = Pin<Box<dyn Future<Output = anyhow::Result<PublishPayload>> + Send>>;

/// What to publish (`DeferredPublishPayload`): a file the queue prepares
/// first (a capture export, a picked file), shown in the queue meanwhile.
/// Every caller defers, so the web's ready-payload input has no variant.
pub enum PublishJob {
    Deferred {
        title: String,
        size_bytes: u64,
        thumb_url: Option<String>,
        thumb_blurhash: Option<String>,
        local_capture_id: Option<String>,
        /// Runs on tokio; cancelled by dropping.
        prepare: Box<dyn FnOnce() -> PrepareFuture + Send>,
    },
}

/// Enqueues `job` in the upload queue (`publishClip`). It resolves right
/// away to the clip id the upload will use (the web's `clipId`, nullable
/// there too), and fails when nobody is signed in.
pub fn publish(job: PublishJob, cx: &mut App) -> Task<anyhow::Result<Option<String>>> {
    let result = UploadQueue::global(cx).update(cx, |queue, cx| queue.publish(job, cx));
    Task::ready(result.map(Some))
}

/// Every row of the upload queue: downloads, this app's uploads, and the
/// server's encode queue (`useUploadQueueItems`).
pub fn queue_items(cx: &mut App) -> Vec<QueueItem> {
    let queue = UploadQueue::global(cx);
    queue.read(cx).items(cx)
}

/// The floating upload button and its queue popover, drawn by the shell
/// over the page area. The window is unused since the upload editor went
/// away; the shell, which another agent owns, still passes it.
pub fn upload_center(_window: &mut Window, cx: &mut App) -> AnyElement {
    center::UploadCenter::global(cx).into_any_element()
}

/// The extension as a short uppercase label ("MP4"), or None when the name
/// has no recognizable one (`fileExtensionLabel`).
fn file_extension_label(name: &str) -> Option<String> {
    let index = name.rfind('.').filter(|index| *index > 0)?;
    let extension = &name[index + 1..];
    (!extension.is_empty()
        && extension.len() <= 5
        && extension.chars().all(|c| c.is_ascii_alphanumeric()))
    .then(|| extension.to_ascii_uppercase())
}

/// A clip's share link on the selected server (`absoluteClipHref`).
fn clip_link(api: &Api, game_slug: Option<&str>, clip_id: &str) -> String {
    api.url(&format!(
        "/games/{}/clips/{}",
        segment(game_slug.unwrap_or("uncategorised")),
        segment(clip_id)
    ))
    .to_string()
}

/// Asks for one file.
fn pick_file(prompt: SharedString, cx: &App) -> Task<anyhow::Result<Option<PathBuf>>> {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(prompt),
    });
    cx.background_spawn(async move { Ok(paths.await??.and_then(|paths| paths.into_iter().next())) })
}
