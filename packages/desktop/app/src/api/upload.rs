//! Endpoints for uploads: initiating, sending, finalizing, and the encode
//! queue (`clips.initiate`, `uploadClipSource`, `/api/events/clips/queue`),
//! plus the searches the clip metadata pickers run.

use std::io::SeekFrom;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use futures::StreamExt;
use reqwest::{Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::*;

/// Each part and the completion get this many tries on one ticket before
/// the upload fails; transient errors back off 1s, then 2s.
const UPLOAD_ATTEMPTS: u32 = 3;
const UPLOAD_RETRY_BASE: Duration = Duration::from_secs(1);
const MIN_UPLOAD_TIMEOUT: Duration = Duration::from_secs(30);
const UPLOAD_TIMEOUT_GRACE_SECS: i64 = 30;
/// How often a part reports progress while it streams.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// The server sends a heartbeat every 25 s; a stream silent for longer is
/// dead.
const QUEUE_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// `InitiateClipInput`.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitiateClip {
    pub client_clip_id: String,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub game_id: Option<String>,
    pub privacy: Privacy,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mentioned_user_ids: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_start_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_end_ms: Option<u64>,
}

/// `UploadTicket`: parts of `chunk_size_bytes`, until `expires_at` (unix s).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadTicket {
    pub chunk_size_bytes: u64,
    pub expires_at: i64,
}

/// `InitiateClipResponse`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitiatedClip {
    pub clip_id: String,
    pub ticket: UploadTicket,
}

/// A row of the signed-in user's upload and encode queue (`QueueClip`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QueueClip {
    pub id: String,
    pub title: String,
    pub status: ClipStatus,
    pub encode_active: bool,
    pub encode_progress: f32,
    pub encode_stage: Option<String>,
    pub encode_tier: Option<String>,
    pub encode_tier_index: Option<u32>,
    pub encode_tier_count: Option<u32>,
    pub failure_reason: Option<String>,
    pub has_thumb: bool,
    pub thumb_version: Option<String>,
    pub thumb_blur_hash: Option<String>,
    pub game_id: Option<String>,
    pub game_slug: Option<String>,
}

/// A change to the queue (`QueueEvent`).
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum QueueEvent {
    Upsert {
        clip: Box<QueueClip>,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        id: String,
        encode_progress: f32,
    },
    Remove {
        id: String,
    },
}

/// What the queue stream delivers: the whole queue on connect, then changes.
#[derive(Clone, Debug)]
pub enum QueueMessage {
    Snapshot(Vec<QueueClip>),
    Event(QueueEvent),
}

/// A SteamGridDB search hit (`SteamGridDBSearchResult`); picking one
/// resolves it into a server game.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamGridDbGame {
    pub id: i64,
    pub name: String,
    #[serde(rename = "release_date")]
    pub release_date: Option<i64>,
    pub types: Vec<String>,
    pub verified: bool,
    pub icon_url: Option<String>,
    pub logo_url: Option<String>,
}

#[derive(Deserialize)]
struct TagSearch {
    tags: Vec<String>,
}

fn clip_path(id: &str, suffix: &str) -> String {
    format!("/api/clips/{}{suffix}", segment(id))
}

/// Whether a failed part or completion may be sent again on the same
/// ticket: network failures, timeouts, and server hiccups. 501 and 507 are
/// permanent (no feature, no disk).
fn is_transient(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<ApiError>() {
        None => true,
        Some(error) => {
            let status = error.status;
            status != StatusCode::NOT_IMPLEMENTED
                && status != StatusCode::INSUFFICIENT_STORAGE
                && (status == StatusCode::REQUEST_TIMEOUT
                    || status == StatusCode::TOO_MANY_REQUESTS
                    || status.is_server_error())
        }
    }
}

/// Until the ticket expires, plus a grace period.
fn ticket_timeout(expires_at: i64) -> Duration {
    let remaining = expires_at - now() + UPLOAD_TIMEOUT_GRACE_SECS;
    Duration::from_secs(remaining.max(0) as u64).max(MIN_UPLOAD_TIMEOUT)
}

impl Api {
    pub async fn initiate_clip(&self, input: &InitiateClip) -> Result<InitiatedClip> {
        self.send_json(Method::POST, "/api/clips/initiate", input)
            .await
    }

    /// Sends the file at `path` as the initiated clip's source in numbered
    /// parts, then completes it (`uploadClipSource`). A failed part is sent
    /// again on the same ticket; any other failure aborts the upload.
    /// `progress` hears the bytes sent so far.
    pub async fn upload_clip_source(
        &self,
        initiated: &InitiatedClip,
        path: &Path,
        size: u64,
        content_type: &str,
        progress: impl Fn(u64) + Send + Sync,
    ) -> Result<()> {
        let upload = clip_path(&initiated.clip_id, "/upload");
        let result = async {
            let chunk = initiated.ticket.chunk_size_bytes.max(1);
            let timeout = ticket_timeout(initiated.ticket.expires_at);
            let parts = size.div_ceil(chunk);
            for index in 0..parts {
                let start = index * chunk;
                let len = chunk.min(size - start);
                let url = format!("{upload}/chunks/{}", index + 1);
                self.with_retry(|| {
                    self.upload_part(&url, path, start, len, content_type, timeout, &progress)
                })
                .await?;
            }
            let complete = format!("{upload}/complete");
            self.with_retry(|| self.send_empty(Method::POST, &complete))
                .await?;
            progress(size);
            Ok(())
        }
        .await;
        if result.is_err() {
            self.abort_clip_upload(&initiated.clip_id).await;
        }
        result
    }

    async fn with_retry<F, Fut>(&self, run: F) -> Result<()>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<()>>,
    {
        let mut attempt = 1;
        loop {
            match run().await {
                Ok(()) => return Ok(()),
                Err(error) if attempt >= UPLOAD_ATTEMPTS || !is_transient(&error) => {
                    return Err(error);
                }
                Err(_) => {}
            }
            tokio::time::sleep(UPLOAD_RETRY_BASE * 2u32.pow(attempt - 1)).await;
            attempt += 1;
        }
    }

    /// Streams `len` bytes of the file from `start` as one part, without
    /// reading the part into memory.
    #[allow(clippy::too_many_arguments)]
    async fn upload_part(
        &self,
        url: &str,
        path: &Path,
        start: u64,
        len: u64,
        content_type: &str,
        timeout: Duration,
        progress: &(impl Fn(u64) + Send + Sync),
    ) -> Result<()> {
        let mut file = tokio::fs::File::open(path).await?;
        file.seek(SeekFrom::Start(start)).await?;
        let (sent_tx, mut sent_rx) = futures::channel::mpsc::unbounded::<u64>();
        let reader = file.take(len);
        let body = futures::stream::unfold((reader, 0u64), move |(mut reader, sent)| {
            let sent_tx = sent_tx.clone();
            async move {
                let mut buffer = vec![0u8; 256 * 1024];
                match reader.read(&mut buffer).await {
                    Ok(0) => None,
                    Ok(read) => {
                        buffer.truncate(read);
                        let sent = sent + read as u64;
                        let _ = sent_tx.unbounded_send(sent);
                        Some((Ok::<_, std::io::Error>(buffer), (reader, sent)))
                    }
                    Err(error) => Some((Err(error), (reader, sent))),
                }
            }
        });
        let request = self
            .request(Method::PUT, url)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CONTENT_LENGTH, len)
            .timeout(timeout)
            .body(reqwest::Body::wrap_stream(body));
        let send = self.send(request);
        futures::pin_mut!(send);
        let mut reported = Instant::now();
        loop {
            tokio::select! {
                result = &mut send => {
                    result?;
                    progress(start + len);
                    return Ok(());
                }
                Some(sent) = sent_rx.next() => {
                    if reported.elapsed() >= PROGRESS_INTERVAL {
                        reported = Instant::now();
                        progress(start + sent);
                    }
                }
            }
        }
    }

    /// Drops an unfinished upload's ticket and parts (best effort; the
    /// server's maintenance also removes expired tickets).
    pub async fn abort_clip_upload(&self, id: &str) {
        let _ = self
            .send_empty(Method::DELETE, &clip_path(id, "/upload"))
            .await;
    }

    pub async fn finalize_clip(&self, id: &str) -> Result<Clip> {
        self.post_for(&clip_path(id, "/finalize")).await
    }

    pub async fn mark_upload_failed(&self, id: &str) -> Result<()> {
        self.send_empty(Method::POST, &clip_path(id, "/fail")).await
    }

    pub async fn dismiss_queue_clip(&self, id: &str) -> Result<()> {
        self.send_empty(Method::POST, &clip_path(id, "/queue-dismissal"))
            .await
    }

    pub async fn re_encode_clip(&self, id: &str) -> Result<Clip> {
        self.post_for(&clip_path(id, "/re-encode")).await
    }

    async fn post_for<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        Ok(self
            .send(self.request(Method::POST, path))
            .await?
            .json()
            .await?)
    }

    /// Follows the queue stream until it ends or fails, handing each
    /// message to `on_message`.
    pub async fn follow_queue(&self, mut on_message: impl FnMut(QueueMessage)) -> Result<()> {
        let response = self
            .send(
                self.request(Method::GET, "/api/events/clips/queue")
                    .header(header::ACCEPT, "text/event-stream"),
            )
            .await?;
        let mut stream = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        loop {
            let chunk = tokio::time::timeout(QUEUE_IDLE_TIMEOUT, stream.next())
                .await
                .map_err(|_| anyhow!("The queue stream went quiet."))?;
            let Some(chunk) = chunk else { return Ok(()) };
            buffer.extend(chunk?.iter().filter(|byte| **byte != b'\r'));
            while let Some(end) = buffer.windows(2).position(|pair| pair == b"\n\n") {
                let block: Vec<u8> = buffer.drain(..end + 2).collect();
                if let Some(message) = parse_queue_block(&String::from_utf8_lossy(&block)) {
                    on_message(message);
                }
            }
        }
    }

    /// SteamGridDB titles matching `query` (`games.search`).
    pub async fn search_steamgriddb(&self, query: &str) -> Result<Vec<SteamGridDbGame>> {
        self.get(&with_query(
            "/api/games/search",
            &[("q", Some(query.into()))],
        ))
        .await
    }

    /// Games already on the server matching `query` (`games.localSearch`).
    pub async fn search_local_games(&self, query: &str) -> Result<Vec<GameRef>> {
        self.get(&with_query(
            "/api/games/local-search",
            &[("q", Some(query.into()))],
        ))
        .await
    }

    /// Adds the SteamGridDB title to the server's games, or finds it there.
    pub async fn resolve_game(&self, steamgriddb_id: i64) -> Result<GameRef> {
        self.send_json(
            Method::POST,
            "/api/games/resolve",
            &serde_json::json!({ "steamgriddbId": steamgriddb_id }),
        )
        .await
    }

    pub async fn search_users(&self, query: &str, limit: u32) -> Result<Vec<UserSummary>> {
        self.get(&with_query(
            "/api/users/search",
            &[
                ("q", Some(query.into())),
                ("limit", Some(limit.to_string())),
            ],
        ))
        .await
    }

    pub async fn search_tags(&self, query: &str) -> Result<Vec<String>> {
        let found: TagSearch = self
            .get(&with_query("/api/tags", &[("q", Some(query.into()))]))
            .await?;
        Ok(found.tags)
    }
}

/// One server-sent event: `event:` names it, `data:` lines carry the JSON.
fn parse_queue_block(block: &str) -> Option<QueueMessage> {
    let mut event = "message";
    let mut data = String::new();
    for line in block.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            event = value.trim();
        } else if let Some(value) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(value.strip_prefix(' ').unwrap_or(value));
        }
    }
    match event {
        "snapshot" => serde_json::from_str(&data).ok().map(QueueMessage::Snapshot),
        "upsert" | "progress" | "remove" => {
            serde_json::from_str(&data).ok().map(QueueMessage::Event)
        }
        _ => None,
    }
}
