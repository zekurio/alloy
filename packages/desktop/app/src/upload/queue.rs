//! The upload queue (`createUploadQueueStore`, `upload-flow-runner`,
//! `upload-queue-mapping`, `useUploadQueueItems`, `useUploadQueueSummary`,
//! `useUploadQueueStream`): this app's uploads until the server takes them
//! over, the server's encode queue (followed while signed in), and the
//! desktop's clip downloads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alloy_desktop::capture_library::{DownloadState, DownloadStatus};
use anyhow::{Result, anyhow};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui_kit::*;
use serde_json::json;
use tokio::task::AbortHandle;

use super::{PrepareFuture, PublishJob, PublishPayload};
use crate::api::upload::{InitiateClip, QueueClip, QueueEvent, QueueMessage};
use crate::api::{Api, ClipStatus, is_unauthorized, segment, with_query};
use crate::app::AppState;
use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::pages::invalidate_clips;
use crate::settings::panel::error_message;
use crate::ui::toast;
use crate::{format, runtime};

const STREAM_RETRY_MAX: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueStatus {
    Preparing,
    Uploading,
    Queued,
    Published,
    Downloading,
    Downloaded,
    Failed,
}

impl QueueStatus {
    /// Terminal and successful (`isCompletedQueueStatus`).
    pub fn is_completed(self) -> bool {
        matches!(self, Self::Published | Self::Downloaded)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueKind {
    Upload,
    Download,
}

/// A row's coarse phase (`QueuePhase`), which picks its tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueuePhase {
    Upload,
    Processing,
    Download,
}

/// Which owner a row's actions go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowSource {
    Local(u64),
    Server {
        id: String,
        game_slug: Option<String>,
    },
    Download {
        clip_id: String,
        item: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RowActions {
    pub cancel: bool,
    pub open: bool,
    pub copy_link: bool,
    pub retry: bool,
    pub dismiss: bool,
}

/// One row of the queue (`QueueItem`).
#[derive(Clone, Debug)]
pub struct QueueItem {
    /// The server clip id once known, else a local key.
    pub id: String,
    pub local_capture_id: Option<String>,
    pub title: String,
    pub kind: QueueKind,
    pub phase: QueuePhase,
    pub status: QueueStatus,
    /// 0 to 100.
    pub progress: f32,
    /// False for handoff states without meaningful numeric progress.
    pub show_progress: bool,
    /// Progress is real but not yet a number: draw a sweep, not 0%.
    pub indeterminate: bool,
    /// "Uploading", "Encoding 1080p (2/3)", "Failed".
    pub label: SharedString,
    /// Byte counts or an error message.
    pub detail: String,
    /// Seeds the placeholder tint.
    pub seed: String,
    pub thumb_url: Option<String>,
    pub thumb_blurhash: Option<String>,
    /// A local poster kept until the server's own thumbnail loads.
    pub thumb_fallback_url: Option<String>,
    pub(super) source: RowSource,
    pub(super) actions: RowActions,
}

/// The rows collapsed for the upload center (`UploadQueueSummary`).
pub(super) struct Summary {
    pub items: Vec<QueueItem>,
    pub active: usize,
    pub failed: usize,
}

/// The stage label of an encode run (`encodeStageLabel`), shared by every
/// surface that shows processing so they read the same.
pub fn encode_stage_label(
    stage: Option<&str>,
    tier: Option<&str>,
    index: Option<u32>,
    count: Option<u32>,
) -> SharedString {
    match stage {
        Some("downloading") => t("Downloading"),
        Some("encoding") => match (tier, index.filter(|i| *i > 0), count.filter(|c| *c > 0)) {
            (Some(tier), Some(index), Some(count)) => tf(
                "Encoding {tier} ({index}/{count})",
                &[("tier", &tier), ("index", &index), ("count", &count)],
            ),
            _ => t("Encoding"),
        },
        Some("finalizing") => t("Finalizing"),
        _ => t("Processing"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveStatus {
    Preparing,
    Initiating,
    Uploading,
    Finalizing,
    Error,
}

/// A running attempt. Dropping it stops the transfer; a server-owned
/// upload is detached instead, so a finalize in flight still lands.
struct Job {
    abort: Option<AbortHandle>,
    _updates: Task<()>,
}

impl Job {
    fn detach(mut self) {
        self.abort = None;
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
    }
}

/// An upload this app still owns (`ActiveUpload`).
struct ActiveUpload {
    local_id: u64,
    clip_id: Option<String>,
    local_capture_id: Option<String>,
    server_clip_created: bool,
    title: String,
    bytes_total: u64,
    bytes_loaded: u64,
    status: ActiveStatus,
    error: Option<String>,
    thumb_url: Option<String>,
    thumb_blurhash: Option<String>,
    /// Kept once ready so a failed transfer retries without preparing again.
    prepared: Option<Prepared>,
    job: Option<Job>,
}

impl ActiveUpload {
    fn can_retry(&self) -> bool {
        self.status == ActiveStatus::Error && self.prepared.is_some()
    }
}

/// A prepared payload, shared by its row and the attempt sending it. The
/// web holds the prepared file in memory, so it goes when both let go of
/// it; here the last clone deletes the file instead.
#[derive(Clone)]
struct Prepared(Arc<PreparedFile>);

struct PreparedFile {
    payload: PublishPayload,
    /// Only a file in the app cache is the queue's to delete: a prepare
    /// step writes its export or copy there.
    owned: bool,
}

impl Prepared {
    fn new(payload: PublishPayload, cache: &Path) -> Self {
        let owned = payload.file.starts_with(cache);
        Self(Arc::new(PreparedFile { payload, owned }))
    }

    fn payload(&self) -> &PublishPayload {
        &self.0.payload
    }
}

impl Drop for PreparedFile {
    fn drop(&mut self) {
        if !self.owned {
            return;
        }
        let file = &self.payload.file;
        if let Err(error) = std::fs::remove_file(file)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("Could not delete {}: {error}", file.display());
        }
    }
}

enum Attempt {
    /// Runs the job's prepare step, whose file lands in `cache`.
    Prepare {
        prepare: Box<dyn FnOnce() -> PrepareFuture + Send>,
        cache: PathBuf,
    },
    Upload(Prepared),
}

/// What an attempt reports back from tokio.
enum Update {
    Prepared(Prepared),
    Initiated(String),
    Progress(u64),
    Finalizing,
    Done,
    Failed(String),
}

pub struct UploadQueue {
    active: Vec<ActiveUpload>,
    server: Vec<QueueClip>,
    retained_thumbs: HashMap<String, String>,
    downloads: Vec<DownloadState>,
    ready_seen: HashSet<String>,
    thumb_seen: HashSet<String>,
    /// The server and user the stream follows.
    connection: Option<(String, String)>,
    stream: Option<Task<()>>,
    library_revision: Option<u64>,
    next_local_id: u64,
    _subscriptions: [Subscription; 2],
}

struct QueueHandle(Entity<UploadQueue>);

impl Global for QueueHandle {}

impl UploadQueue {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(handle) = cx.try_global::<QueueHandle>() {
            return handle.0.clone();
        }
        let queue = cx.new(Self::new);
        cx.set_global(QueueHandle(queue.clone()));
        queue
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let mut queue = Self {
            active: Vec::new(),
            server: Vec::new(),
            retained_thumbs: HashMap::new(),
            downloads: Vec::new(),
            ready_seen: HashSet::new(),
            thumb_seen: HashSet::new(),
            connection: None,
            stream: None,
            library_revision: None,
            next_local_id: 0,
            _subscriptions: [
                cx.observe_global::<AppState>(|this, cx| this.sync_connection(cx)),
                cx.observe_global::<Desktop>(|this, cx| this.sync_downloads(cx)),
            ],
        };
        queue.sync_connection(cx);
        queue.sync_downloads(cx);
        queue
    }

    /// Follows the selected server's queue while signed in. A sign-out or
    /// server switch drops every local upload, so nothing keeps running for
    /// a session no queue shows any more.
    fn sync_connection(&mut self, cx: &mut Context<Self>) {
        let key = AppState::get(cx)
            .connection
            .as_ref()
            .map(|connection| (connection.api.origin_string(), connection.user.id.clone()));
        if key == self.connection {
            return;
        }
        self.connection = key;
        self.active.clear();
        self.server.clear();
        self.retained_thumbs.clear();
        self.ready_seen.clear();
        self.thumb_seen.clear();
        self.stream = AppState::api(cx).map(|api| Self::follow(api, cx));
        cx.notify();
    }

    /// The queue stream: a snapshot on connect, then changes. It reconnects
    /// with backoff and stops once the server refuses the session.
    fn follow(api: Api, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut backoff = Duration::from_secs(1);
            loop {
                let (sender, mut receiver) = mpsc::unbounded();
                let stream_api = api.clone();
                let handle = runtime::handle().spawn(async move {
                    stream_api
                        .follow_queue(move |message| {
                            let _ = sender.unbounded_send(message);
                        })
                        .await
                });
                let guard = AbortOnDrop(handle.abort_handle());
                while let Some(message) = receiver.next().await {
                    backoff = Duration::from_secs(1);
                    if this.update(cx, |this, cx| this.apply(message, cx)).is_err() {
                        return;
                    }
                }
                drop(guard);
                if let Ok(Err(error)) = handle.await {
                    if is_unauthorized(&error) {
                        return;
                    }
                    log::warn!("Upload queue stream failed: {error:#}");
                }
                cx.background_executor().timer(backoff).await;
                backoff = (backoff * 2).min(STREAM_RETRY_MAX);
            }
        })
    }

    fn apply(&mut self, message: QueueMessage, cx: &mut Context<Self>) {
        let mut completed = false;
        match message {
            QueueMessage::Snapshot(rows) => {
                completed = rows.iter().any(|row| {
                    self.server
                        .iter()
                        .any(|old| old.id == row.id && old.encode_active && !row.encode_active)
                });
                self.server = rows;
            }
            QueueMessage::Event(QueueEvent::Upsert { clip }) => {
                match self.server.iter_mut().find(|row| row.id == clip.id) {
                    Some(row) => {
                        completed = row.encode_active && !clip.encode_active;
                        *row = *clip;
                    }
                    // New rows go on top, as the server orders them.
                    None => self.server.insert(0, *clip),
                }
            }
            QueueMessage::Event(QueueEvent::Progress {
                id,
                encode_progress,
            }) => {
                if let Some(row) = self.server.iter_mut().find(|row| row.id == id) {
                    row.encode_progress = encode_progress;
                }
            }
            QueueMessage::Event(QueueEvent::Remove { id }) => {
                let before = self.server.len();
                self.server.retain(|row| row.id != id);
                // A dismissed clip also leaves when its re-encode finishes.
                completed = self.server.len() != before;
            }
        }
        self.sync_server(completed, cx);
        cx.notify();
    }

    /// Hands finished local uploads to their server rows, and refreshes clip
    /// lists when a row gains a thumbnail or is published
    /// (`syncServerQueue`).
    fn sync_server(&mut self, mut changed: bool, cx: &mut Context<Self>) {
        let mut index = 0;
        while index < self.active.len() {
            let entry = &self.active[index];
            let handed_off = entry.status != ActiveStatus::Uploading
                && entry.clip_id.as_ref().is_some_and(|clip_id| {
                    self.server.iter().any(|row| {
                        &row.id == clip_id
                            && matches!(row.status, ClipStatus::Processing | ClipStatus::Ready)
                    })
                });
            if !handed_off {
                index += 1;
                continue;
            }
            let mut entry = self.active.remove(index);
            if let (Some(clip_id), Some(thumb)) = (entry.clip_id.clone(), entry.thumb_url.clone()) {
                self.retained_thumbs.insert(clip_id, thumb);
            }
            if let Some(job) = entry.job.take() {
                job.detach();
            }
        }
        for row in &self.server {
            if row.has_thumb && self.thumb_seen.insert(row.id.clone()) {
                changed = true;
            }
            if row.status == ClipStatus::Ready && self.ready_seen.insert(row.id.clone()) {
                changed = true;
            }
        }
        let ids: HashSet<&str> = self.server.iter().map(|row| row.id.as_str()).collect();
        let local: HashSet<&str> = self
            .active
            .iter()
            .filter_map(|entry| entry.clip_id.as_deref())
            .collect();
        self.retained_thumbs
            .retain(|id, _| ids.contains(id.as_str()) || local.contains(id.as_str()));
        if changed {
            invalidate_clips(cx);
        }
    }

    /// Re-reads the desktop's clip downloads when the library changes.
    fn sync_downloads(&mut self, cx: &mut Context<Self>) {
        if Desktop::runtime(cx).is_none() {
            return;
        }
        let revision = cx.global::<Desktop>().library_revision;
        if self.library_revision == Some(revision) {
            return;
        }
        self.library_revision = Some(revision);
        let list = Desktop::invoke("recording.listClipDownloads", Vec::new(), cx);
        cx.spawn(async move |this, cx| {
            let Ok(value) = list.await else { return };
            let Ok(downloads) = serde_json::from_value::<Vec<DownloadState>>(value) else {
                return;
            };
            this.update(cx, |this, cx| {
                this.downloads = downloads;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Enqueues `job` (`publishClip`) and returns the clip id it reserves
    /// up front, so the library shows the capture as uploading while it is
    /// still being prepared.
    pub fn publish(&mut self, job: PublishJob, cx: &mut Context<Self>) -> Result<String> {
        if AppState::api(cx).is_none() {
            return Err(anyhow!(t("Sign in to upload.")));
        }
        let PublishJob::Deferred {
            title,
            size_bytes,
            thumb_url,
            thumb_blurhash,
            local_capture_id,
            prepare,
        } = job;
        let local_id = self.next_local_id;
        self.next_local_id += 1;
        let clip_id = uuid::Uuid::new_v4().to_string();
        if let Some(capture) = &local_capture_id {
            link_capture(capture, Some(&clip_id), None, cx);
        }
        self.active.push(ActiveUpload {
            local_id,
            clip_id: Some(clip_id.clone()),
            local_capture_id,
            server_clip_created: false,
            title,
            bytes_total: size_bytes,
            bytes_loaded: 0,
            status: ActiveStatus::Preparing,
            error: None,
            thumb_url,
            thumb_blurhash,
            prepared: None,
            job: None,
        });
        let cache = AppState::get(cx).paths.cache.clone();
        self.start(local_id, Attempt::Prepare { prepare, cache }, cx);
        cx.notify();
        Ok(clip_id)
    }

    /// Runs one attempt on tokio and applies what it reports.
    fn start(&mut self, local_id: u64, attempt: Attempt, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let Some(entry) = self.entry_mut(local_id) else {
            return;
        };
        let client_clip_id = entry
            .clip_id
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        let (sender, mut updates) = mpsc::unbounded();
        let handle = runtime::handle().spawn(run_attempt(api, attempt, client_clip_id, sender));
        let receive = cx.spawn(async move |this, cx| {
            while let Some(update) = updates.next().await {
                if this
                    .update(cx, |this, cx| this.on_update(local_id, update, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        entry.job = Some(Job {
            abort: Some(handle.abort_handle()),
            _updates: receive,
        });
    }

    fn entry_mut(&mut self, local_id: u64) -> Option<&mut ActiveUpload> {
        self.active
            .iter_mut()
            .find(|entry| entry.local_id == local_id)
    }

    fn on_update(&mut self, local_id: u64, update: Update, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_mut(local_id) else {
            return;
        };
        match update {
            Update::Prepared(prepared) => {
                let payload = prepared.payload();
                entry.title = payload.title.clone();
                entry.bytes_total = payload.size_bytes;
                entry.bytes_loaded = 0;
                if payload.local_capture_id.is_some() {
                    entry.local_capture_id = payload.local_capture_id.clone();
                }
                entry.status = ActiveStatus::Initiating;
                entry.prepared = Some(prepared);
            }
            Update::Initiated(clip_id) => {
                entry.clip_id = Some(clip_id.clone());
                entry.server_clip_created = true;
                entry.status = ActiveStatus::Uploading;
                if let Some(capture) = entry.local_capture_id.clone() {
                    let source = entry
                        .prepared
                        .as_ref()
                        .and_then(|prepared| prepared.payload().local_clip_source);
                    link_capture(&capture, Some(&clip_id), source, cx);
                }
                invalidate_clips(cx);
            }
            Update::Progress(loaded) => entry.bytes_loaded = loaded,
            Update::Finalizing => entry.status = ActiveStatus::Finalizing,
            Update::Done => {
                let index = self
                    .active
                    .iter()
                    .position(|entry| entry.local_id == local_id);
                if let Some(index) = index {
                    let mut entry = self.active.remove(index);
                    if let (Some(clip_id), Some(thumb)) =
                        (entry.clip_id.take(), entry.thumb_url.take())
                    {
                        self.retained_thumbs.insert(clip_id, thumb);
                    }
                    if let Some(job) = entry.job.take() {
                        job.detach();
                    }
                }
                invalidate_clips(cx);
            }
            Update::Failed(message) => {
                entry.job = None;
                entry.status = ActiveStatus::Error;
                entry.error = Some(message.clone());
                if entry.server_clip_created {
                    invalidate_clips(cx);
                } else if let (Some(capture), Some(_)) =
                    (entry.local_capture_id.clone(), entry.clip_id.as_ref())
                {
                    link_capture(&capture, None, None, cx);
                }
            }
        }
        cx.notify();
    }

    /// Retries a failed local upload with a fresh clip id: initiation
    /// rejects a client id it has seen (`retryUpload`).
    fn retry_local(&mut self, local_id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_mut(local_id) else {
            return;
        };
        if !entry.can_retry() {
            return;
        }
        let Some(prepared) = entry.prepared.clone() else {
            return;
        };
        let stale = entry.clip_id.take().filter(|_| entry.server_clip_created);
        entry.server_clip_created = false;
        entry.error = None;
        entry.bytes_loaded = 0;
        entry.status = ActiveStatus::Initiating;
        if let Some(stale) = stale {
            delete_clip(stale, cx);
        }
        self.start(local_id, Attempt::Upload(prepared), cx);
        cx.notify();
    }

    /// Stops a local upload and drops whatever the server already holds of
    /// it (`cancelLocalUpload`).
    fn cancel_local(&mut self, local_id: u64, cx: &mut Context<Self>) {
        let Some(index) = self
            .active
            .iter()
            .position(|entry| entry.local_id == local_id)
        else {
            return;
        };
        let mut entry = self.active.remove(index);
        entry.job = None;
        if let (Some(capture), Some(_)) = (&entry.local_capture_id, &entry.clip_id) {
            link_capture(capture, None, None, cx);
        }
        // An initiate still in flight may have created the clip already.
        let reserved = entry.server_clip_created
            || matches!(
                entry.status,
                ActiveStatus::Initiating | ActiveStatus::Uploading | ActiveStatus::Finalizing
            );
        if let (Some(clip_id), true) = (entry.clip_id, reserved) {
            self.retained_thumbs.remove(&clip_id);
            delete_clip(clip_id, cx);
        }
        cx.notify();
    }

    /// Removes a server row and deletes its clip (`cancelRow`).
    fn cancel_server(&mut self, id: &str, cx: &mut Context<Self>) {
        self.retained_thumbs.remove(id);
        self.server.retain(|row| row.id != id);
        delete_clip(id.to_owned(), cx);
        cx.notify();
    }

    fn dismiss_server(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.retained_thumbs.remove(id);
        let id = id.to_owned();
        let request = {
            let id = id.clone();
            runtime::io(async move { api.dismiss_queue_clip(&id).await })
        };
        cx.spawn(async move |this, cx| match request.await {
            Ok(()) => {
                this.update(cx, |this, cx| {
                    this.server.retain(|row| {
                        row.id != id
                            || matches!(row.status, ClipStatus::Pending | ClipStatus::Processing)
                            || row.encode_active
                    });
                    cx.notify();
                })
                .ok();
            }
            Err(error) => {
                cx.update(|cx| {
                    toast::error(error_message(&error, "Couldn't remove from queue"), cx)
                });
            }
        })
        .detach();
    }

    fn re_encode(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let id = id.to_owned();
        let request = runtime::io(async move { api.re_encode_clip(&id).await });
        cx.spawn(async move |_, cx| {
            if let Err(error) = request.await {
                log::warn!("Re-encode failed: {error:#}");
            }
            cx.update(invalidate_clips);
        })
        .detach();
    }

    fn remove_download(&mut self, clip_id: &str, cx: &mut Context<Self>) {
        self.downloads
            .retain(|download| download.clip_id != clip_id);
        let cancel = Desktop::invoke("recording.cancelClipDownload", vec![json!(clip_id)], cx);
        cx.background_spawn(async move {
            if let Err(error) = cancel.await {
                log::warn!("Failed to cancel the clip download: {error:#}");
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn cancel(&mut self, source: &RowSource, cx: &mut Context<Self>) {
        match source {
            RowSource::Local(local_id) => self.cancel_local(*local_id, cx),
            RowSource::Server { id, .. } => self.cancel_server(id, cx),
            RowSource::Download { clip_id, .. } => self.remove_download(clip_id, cx),
        }
    }

    pub(super) fn retry(&mut self, source: &RowSource, cx: &mut Context<Self>) {
        match source {
            RowSource::Local(local_id) => self.retry_local(*local_id, cx),
            RowSource::Server { id, .. } => self.re_encode(id, cx),
            RowSource::Download { .. } => {}
        }
    }

    pub(super) fn dismiss(&mut self, source: &RowSource, cx: &mut Context<Self>) {
        match source {
            // A failed preparation cannot run again: its closure is spent.
            RowSource::Local(local_id) => {
                self.active.retain(|entry| entry.local_id != *local_id);
                cx.notify();
            }
            RowSource::Server { id, .. } => self.dismiss_server(id, cx),
            RowSource::Download { clip_id, .. } => self.remove_download(clip_id, cx),
        }
    }

    /// Every visible row: downloads, then local uploads, then the server's
    /// rows that no local upload stands for.
    pub fn items(&self, cx: &App) -> Vec<QueueItem> {
        let api = AppState::api(cx);
        let local_ids: HashSet<&str> = self
            .active
            .iter()
            .filter_map(|entry| entry.clip_id.as_deref())
            .collect();
        let mut items: Vec<QueueItem> = self
            .downloads
            .iter()
            .map(|download| download_item(download, api.as_ref()))
            .collect();
        items.extend(self.active.iter().map(local_item));
        items.extend(
            self.server
                .iter()
                .filter(|row| !local_ids.contains(row.id.as_str()))
                .map(|row| server_item(row, self.retained_thumbs.get(&row.id), api.as_ref())),
        );
        items
    }

    /// The upload center's view of the queue, or None when it is empty.
    pub(super) fn summary(&self, cx: &App) -> Option<Summary> {
        let items = self.items(cx);
        if items.is_empty() {
            return None;
        }
        let active: Vec<&QueueItem> = items
            .iter()
            .filter(|item| item.status != QueueStatus::Failed && !item.status.is_completed())
            .collect();
        let failed = items
            .iter()
            .filter(|item| item.status == QueueStatus::Failed)
            .count();
        let active = active.len();
        Some(Summary {
            items,
            active,
            failed,
        })
    }
}

struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// One attempt: prepare (deferred jobs), reserve the clip, send the file,
/// and finalize (`startUpload`, `completeUpload`). A failure after the clip
/// exists marks it failed on the server.
async fn run_attempt(
    api: Api,
    attempt: Attempt,
    client_clip_id: String,
    updates: mpsc::UnboundedSender<Update>,
) {
    let send = |update| {
        let _ = updates.unbounded_send(update);
    };
    // Held until the attempt ends, so the file outlives the transfer.
    let prepared = match attempt {
        Attempt::Upload(prepared) => prepared,
        Attempt::Prepare { prepare, cache } => match prepare().await {
            Ok(payload) => {
                let prepared = Prepared::new(payload, &cache);
                send(Update::Prepared(prepared.clone()));
                prepared
            }
            Err(error) => return send(Update::Failed(error.to_string())),
        },
    };
    let payload = prepared.payload();
    let input = initiate_input(payload, client_clip_id);
    let initiated = match api.initiate_clip(&input).await {
        Ok(initiated) => initiated,
        Err(error) => return send(Update::Failed(error.to_string())),
    };
    let clip_id = initiated.clip_id.clone();
    send(Update::Initiated(clip_id.clone()));
    let result = async {
        api.upload_clip_source(
            &initiated,
            &payload.file,
            payload.size_bytes,
            &payload.content_type,
            |loaded| send(Update::Progress(loaded)),
        )
        .await?;
        send(Update::Finalizing);
        api.finalize_clip(&clip_id).await?;
        anyhow::Ok(())
    }
    .await;
    match result {
        Ok(()) => send(Update::Done),
        Err(error) => {
            if let Err(cause) = api.mark_upload_failed(&clip_id).await {
                log::warn!("Failed to mark clip {clip_id} as failed: {cause:#}");
            }
            send(Update::Failed(error.to_string()));
        }
    }
}

fn initiate_input(payload: &PublishPayload, client_clip_id: String) -> InitiateClip {
    let image = payload.content_type.starts_with("image/");
    InitiateClip {
        client_clip_id,
        filename: payload
            .file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "upload".into()),
        content_type: payload.content_type.clone(),
        size_bytes: payload.size_bytes,
        title: payload.title.clone(),
        description: payload.description.clone(),
        game_id: payload.game_id.clone(),
        privacy: payload.privacy,
        mentioned_user_ids: payload.mentioned_user_ids.clone(),
        tags: payload.tags.clone(),
        width: Some(payload.width).filter(|width| *width > 0),
        height: Some(payload.height).filter(|height| *height > 0),
        duration_ms: Some(payload.duration_ms).filter(|ms| !image && *ms > 0),
        trim_start_ms: payload.trim.map(|(start, _)| start),
        trim_end_ms: payload.trim.map(|(_, end)| end),
    }
}

/// Deletes a clip the queue gave up on (best effort).
fn delete_clip(id: String, cx: &mut App) {
    let Some(api) = AppState::api(cx) else { return };
    let request = runtime::io(async move { api.delete_clip(&id).await.map(|()| id) });
    cx.spawn(async move |cx| match request.await {
        Ok(_) => cx.update(invalidate_clips),
        Err(error) => log::warn!("Failed to delete an abandoned upload: {error:#}"),
    })
    .detach();
}

/// Links a library capture to its server clip, or clears the link
/// (`linkLocalCaptureToClip`, `clearLocalCaptureClipLink`).
fn link_capture(capture: &str, clip_id: Option<&str>, source: Option<(u64, u64)>, cx: &mut App) {
    let update = Desktop::invoke(
        "recording.updateLibraryCapture",
        vec![json!({
            "id": capture,
            "uploadedClipId": clip_id,
            "uploadedClipSourceStartMs": source.map(|(start, _)| start),
            "uploadedClipSourceDurationMs": source.map(|(_, duration)| duration),
        })],
        cx,
    );
    cx.spawn(async move |cx| match update.await {
        Ok(_) => cx.update(|cx| cx.global_mut::<Desktop>().library_revision += 1),
        Err(error) => log::warn!("Failed to update the capture's clip link: {error:#}"),
    })
    .detach();
}

fn thumbnail_url(api: Option<&Api>, id: &str, version: Option<&str>) -> Option<String> {
    let path = with_query(
        &format!("/api/clips/{}/thumbnail", segment(id)),
        &[("v", version.map(str::to_owned)), ("w", Some("320".into()))],
    );
    api.map(|api| api.url(&path).to_string())
}

fn local_item(entry: &ActiveUpload) -> QueueItem {
    // 100% means the bytes are flushed; "finalizing" then waits on the server.
    let percent = if entry.bytes_total > 0 {
        ((entry.bytes_loaded as f64 / entry.bytes_total as f64) * 100.)
            .floor()
            .min(100.) as f32
    } else {
        0.
    };
    let (status, label, progress, show_progress, indeterminate, detail) = match entry.status {
        ActiveStatus::Preparing => (
            QueueStatus::Preparing,
            t("Preparing…"),
            0.,
            false,
            true,
            String::new(),
        ),
        ActiveStatus::Initiating => (
            QueueStatus::Queued,
            t("Reserving slot…"),
            0.,
            false,
            true,
            String::new(),
        ),
        ActiveStatus::Uploading => (
            QueueStatus::Uploading,
            t("Uploading"),
            percent,
            true,
            false,
            if entry.bytes_total > 0 {
                format!(
                    "{} / {}",
                    format::bytes(entry.bytes_loaded),
                    format::bytes(entry.bytes_total)
                )
            } else {
                String::new()
            },
        ),
        ActiveStatus::Finalizing => (
            QueueStatus::Uploading,
            t("Uploaded"),
            0.,
            true,
            true,
            String::new(),
        ),
        ActiveStatus::Error => (
            QueueStatus::Failed,
            t("Failed"),
            0.,
            false,
            false,
            entry
                .error
                .clone()
                .unwrap_or_else(|| t("Upload failed").to_string()),
        ),
    };
    let failed = entry.status == ActiveStatus::Error;
    QueueItem {
        id: entry
            .clip_id
            .clone()
            .unwrap_or_else(|| format!("local-{}", entry.local_id)),
        local_capture_id: entry.local_capture_id.clone(),
        title: entry.title.clone(),
        kind: QueueKind::Upload,
        phase: QueuePhase::Upload,
        status,
        progress,
        show_progress,
        indeterminate,
        label,
        detail,
        seed: entry.title.clone(),
        thumb_url: entry.thumb_url.clone(),
        thumb_blurhash: entry.thumb_blurhash.clone(),
        thumb_fallback_url: None,
        source: RowSource::Local(entry.local_id),
        actions: RowActions {
            cancel: true,
            retry: entry.can_retry(),
            dismiss: failed && !entry.can_retry(),
            ..Default::default()
        },
    }
}

fn server_item(row: &QueueClip, fallback: Option<&String>, api: Option<&Api>) -> QueueItem {
    let encode_progress = row.encode_progress.floor().clamp(0., 100.);
    let stage = || {
        encode_stage_label(
            row.encode_stage.as_deref(),
            row.encode_tier.as_deref(),
            row.encode_tier_index,
            row.encode_tier_count,
        )
    };
    let failed = |reason: Option<&String>| {
        (
            QueueStatus::Failed,
            t("Failed"),
            0.,
            false,
            false,
            reason
                .cloned()
                .unwrap_or_else(|| t("Upload failed").to_string()),
        )
    };
    let (status, label, progress, show_progress, indeterminate, detail) = match row.status {
        ClipStatus::Pending => (
            QueueStatus::Queued,
            t("Awaiting upload"),
            0.,
            false,
            true,
            String::new(),
        ),
        // The server caps progress at 99 until the clip is ready.
        ClipStatus::Processing => (
            QueueStatus::Uploading,
            stage(),
            encode_progress,
            true,
            encode_progress <= 0.,
            String::new(),
        ),
        // Ready is the committed playback; a re-encode runs beside it.
        ClipStatus::Ready if row.encode_active => (
            QueueStatus::Uploading,
            if row.encode_stage.is_some() {
                stage()
            } else {
                t("Re-encoding")
            },
            encode_progress,
            true,
            encode_progress <= 0.,
            String::new(),
        ),
        ClipStatus::Ready if row.failure_reason.is_some() => failed(row.failure_reason.as_ref()),
        ClipStatus::Ready => (
            QueueStatus::Published,
            t("Published"),
            100.,
            false,
            false,
            String::new(),
        ),
        ClipStatus::Failed => failed(row.failure_reason.as_ref()),
    };
    let settled =
        !row.encode_active && matches!(row.status, ClipStatus::Ready | ClipStatus::Failed);
    QueueItem {
        id: row.id.clone(),
        local_capture_id: None,
        title: row.title.clone(),
        kind: QueueKind::Upload,
        phase: if row.encode_active {
            QueuePhase::Processing
        } else {
            QueuePhase::Upload
        },
        status,
        progress,
        show_progress,
        indeterminate,
        label,
        detail,
        seed: row.game_id.clone().unwrap_or_else(|| row.id.clone()),
        thumb_url: row
            .has_thumb
            .then(|| thumbnail_url(api, &row.id, row.thumb_version.as_deref()))
            .flatten(),
        thumb_blurhash: row.thumb_blur_hash.clone(),
        thumb_fallback_url: fallback.cloned(),
        source: RowSource::Server {
            id: row.id.clone(),
            game_slug: row.game_slug.clone(),
        },
        actions: RowActions {
            cancel: matches!(row.status, ClipStatus::Pending | ClipStatus::Processing),
            open: matches!(row.status, ClipStatus::Ready | ClipStatus::Failed),
            copy_link: row.status == ClipStatus::Ready,
            retry: !row.encode_active
                && (row.status == ClipStatus::Failed
                    || (row.status == ClipStatus::Ready && row.failure_reason.is_some())),
            dismiss: settled,
        },
    }
}

/// A clip being saved into the local capture library
/// (`downloadToQueueItem`).
fn download_item(download: &DownloadState, api: Option<&Api>) -> QueueItem {
    let (status, label, progress, show_progress, indeterminate, detail) = match download.status {
        DownloadStatus::Downloading => match download.total_bytes.filter(|total| *total > 0) {
            Some(total) => (
                QueueStatus::Downloading,
                t("Downloading"),
                ((download.received_bytes as f64 / total as f64) * 100.)
                    .floor()
                    .min(100.) as f32,
                true,
                false,
                format!(
                    "{} / {}",
                    format::bytes(download.received_bytes),
                    format::bytes(total)
                ),
            ),
            None => (
                QueueStatus::Downloading,
                t("Downloading"),
                0.,
                true,
                true,
                format::bytes(download.received_bytes),
            ),
        },
        DownloadStatus::Completed => (
            QueueStatus::Downloaded,
            t("Saved to library"),
            100.,
            false,
            false,
            String::new(),
        ),
        DownloadStatus::Failed => (
            QueueStatus::Failed,
            t("Failed"),
            0.,
            false,
            false,
            download
                .error
                .clone()
                .unwrap_or_else(|| t("Download failed").to_string()),
        ),
    };
    let downloading = download.status == DownloadStatus::Downloading;
    QueueItem {
        id: format!("download:{}", download.clip_id),
        local_capture_id: None,
        title: download.title.clone(),
        kind: QueueKind::Download,
        phase: QueuePhase::Download,
        status,
        progress,
        show_progress,
        indeterminate,
        label,
        detail,
        seed: download.clip_id.clone(),
        thumb_url: thumbnail_url(api, &download.clip_id, None),
        thumb_blurhash: None,
        thumb_fallback_url: None,
        source: RowSource::Download {
            clip_id: download.clip_id.clone(),
            item: download.library_item_id.clone(),
        },
        actions: RowActions {
            cancel: true,
            open: download.library_item_id.is_some(),
            dismiss: !downloading,
            ..Default::default()
        },
    }
}
