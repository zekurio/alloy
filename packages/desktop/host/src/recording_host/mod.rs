mod models;

use std::{
    collections::{HashMap, HashSet},
    env, fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use alloy_game_detection::{GAME_DETECTIONS_PATH_ENV, GameDetectionCatalog};
use fs2::{available_space, total_space};
use models::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, Notify, RwLock, broadcast, oneshot},
    time::{sleep, timeout},
};
use url::Url;

use crate::capture_library::paths::is_media;

pub use models::{
    PlayNotificationSoundRequest, RecorderHostOptions, RecordingCapture, RecordingCaptureKind,
    RecordingEvent, RecordingSettings, SaveReplayClipRequest,
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONFIGURE_TIMEOUT: Duration = Duration::from_secs(45);
// OBS may take up to eight seconds to flush and stop an output. Keep the
// force windows below bounded after this request grace.
const SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const GRACEFUL_EXIT_TIMEOUT: Duration = Duration::from_millis(1_500);
const FORCED_EXIT_TIMEOUT: Duration = Duration::from_millis(1_500);
/// Wait after the first failed start; each failure in a row doubles it.
const RESPAWN_DELAY: Duration = Duration::from_secs(3);
const RESPAWN_STREAK_RESET: Duration = Duration::from_secs(60);
const MAX_CONSECUTIVE_RESPAWNS: u32 = 5;
/// Longest wait between starts while the agent keeps failing.
const MAX_RESPAWN_BACKOFF: Duration = Duration::from_secs(5 * 60);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
const SETTINGS_FILE: &str = "recording-settings.json";
const CAPTURES_FILE: &str = "recording-captures.json";
const GAME_DETECTION_API_PATH: &str = "/api/desktop/game-detections";
const GAME_DETECTION_CACHE_FILE_NAME: &str = "game-detections.json";
const GAME_DETECTION_META_FILE_NAME: &str = "game-detections.meta.json";
const LEGACY_DISCORD_CACHE_FILE_NAME: &str = "discord-detections.json";
// ETag revalidation is cheap (304), so check hourly for override updates.
// Retry sooner when the server is unreachable or serving an upstream fallback.
const GAME_DETECTION_CACHE_TTL_SECONDS: u64 = 60 * 60;
const GAME_DETECTION_REFRESH_INTERVAL: Duration = Duration::from_secs(60 * 60);
const GAME_DETECTION_RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);
const GAME_DETECTION_FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const GAME_DETECTION_MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetectionRefreshOutcome {
    Fresh,
    RetrySoon,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameDetectionCacheMeta {
    origin: String,
    etag: Option<String>,
    fetched_at_unix_seconds: u64,
}

#[derive(Debug)]
pub enum RecorderHostError {
    Io {
        context: String,
        source: io::Error,
    },
    Json {
        context: String,
        source: serde_json::Error,
    },
    InvalidSettings(String),
    InvalidRequest(String),
    MissingExecutable(PathBuf),
    Protocol(String),
    Process(String),
    Timeout {
        method: String,
    },
    /// The last agent start failed and its retry window is still running.
    /// Carries that failure's message.
    StartBackoff(String),
    Shutdown,
}

impl fmt::Display for RecorderHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::Json { context, source } => write!(formatter, "{context}: {source}"),
            Self::InvalidSettings(message) => {
                write!(formatter, "Invalid recording settings: {message}")
            }
            Self::InvalidRequest(message) => {
                write!(formatter, "Invalid recording request: {message}")
            }
            Self::MissingExecutable(path) => {
                write!(formatter, "Alloy recorder is missing: {}", path.display())
            }
            Self::Protocol(message) => {
                write!(formatter, "Alloy recorder protocol error: {message}")
            }
            Self::Process(message) => write!(formatter, "Alloy recorder process error: {message}"),
            Self::Timeout { method } => {
                write!(formatter, "Alloy recorder timed out during {method}.")
            }
            Self::StartBackoff(message) => formatter.write_str(message),
            Self::Shutdown => formatter.write_str("Alloy recorder host is shut down."),
        }
    }
}

impl std::error::Error for RecorderHostError {}

fn io_error(context: impl Into<String>, source: io::Error) -> RecorderHostError {
    RecorderHostError::Io {
        context: context.into(),
        source,
    }
}

fn json_error(context: impl Into<String>, source: serde_json::Error) -> RecorderHostError {
    RecorderHostError::Json {
        context: context.into(),
        source,
    }
}

/// Empties a folder without removing it. Leftovers are reported and skipped:
/// a file the agent still holds open must not stop it from starting.
fn clear_folder_contents(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let removed = match entry.file_type() {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(error) => Err(error),
        };
        if let Err(error) = removed {
            log::warn!(
                "[alloy-recording-host] could not clear {}: {error}",
                path.display()
            );
        }
    }
}

#[derive(Debug)]
struct PendingResponse {
    sender: oneshot::Sender<Result<WireResponse, RecorderHostError>>,
}

struct Session {
    id: u64,
    stdin: Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, PendingResponse>>,
    next_id: AtomicU64,
    alive: AtomicBool,
    exited: AtomicBool,
    kill_notify: Notify,
}

impl Session {
    async fn spawn(inner: &Arc<Inner>) -> Result<Arc<Self>, RecorderHostError> {
        let options = &inner.options;
        if !options.executable.is_file() {
            return Err(RecorderHostError::MissingExecutable(
                options.executable.clone(),
            ));
        }

        // Disk-mode replay segments are the agent's alone, and it cleans them
        // up when it stops or saves a clip. A crash or a watchdog kill skips
        // that, so the folder is emptied before the next agent starts. Those
        // segments add up to the whole replay buffer, so the removal runs on
        // a blocking thread.
        let scratch = options.replay_scratch_folder.clone();
        off_worker(move || clear_folder_contents(&scratch)).await?;

        let mut command = Command::new(&options.executable);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_runtime_environment(&mut command, options, inner.detection_cache_path.as_deref());

        #[cfg(windows)]
        {
            command.creation_flags(0x0800_0000);
        }

        let mut child = command.spawn().map_err(|source| {
            io_error(
                format!(
                    "Failed to start Alloy recorder {}",
                    options.executable.display()
                ),
                source,
            )
        })?;
        let stdin = child.stdin.take().ok_or_else(|| {
            RecorderHostError::Process("Alloy recorder stdin was not available.".into())
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            RecorderHostError::Process("Alloy recorder stdout was not available.".into())
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            RecorderHostError::Process("Alloy recorder stderr was not available.".into())
        })?;
        let id = inner.next_session_id.fetch_add(1, Ordering::Relaxed);
        let session = Arc::new(Self {
            id,
            stdin: Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            exited: AtomicBool::new(false),
            kill_notify: Notify::new(),
        });

        let stdout_session = Arc::clone(&session);
        let stdout_inner = Arc::downgrade(inner);
        tokio::spawn(async move {
            read_stdout(stdout, stdout_session, stdout_inner).await;
        });

        tokio::spawn(read_stderr(stderr));

        let wait_session = Arc::clone(&session);
        let wait_inner = Arc::downgrade(inner);
        tokio::spawn(async move {
            wait_for_exit(child, wait_session, wait_inner).await;
        });

        tokio::spawn(heartbeat(Arc::clone(&session), Arc::downgrade(inner)));

        Ok(session)
    }

    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        request_timeout: Duration,
    ) -> Result<WireResponse, RecorderHostError> {
        if !self.is_alive() {
            return Err(RecorderHostError::Process(
                "Alloy recorder is not running.".into(),
            ));
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let timeout_millis = u64::try_from(request_timeout.as_millis()).unwrap_or(u64::MAX);
        let request = WireRequest {
            id,
            method: method.to_string(),
            params,
            deadline_unix_ms: Some(now_unix_millis().saturating_add(timeout_millis)),
        };
        let line = serde_json::to_string(&request)
            .map_err(|source| json_error("Failed to encode recorder request", source))?;
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .await
            .insert(id, PendingResponse { sender });

        let started = Instant::now();
        let write_result = async {
            let mut stdin = self.stdin.lock().await;
            stdin.write_all(line.as_bytes()).await?;
            stdin.write_all(b"\n").await
        }
        .await;
        if let Err(source) = write_result {
            self.pending.lock().await.remove(&id);
            self.mark_dead(RecorderHostError::Process(format!(
                "Failed to write {method}: {source}"
            )))
            .await;
            return Err(io_error(
                format!("Failed to write recorder {method}"),
                source,
            ));
        }

        let remaining = request_timeout.saturating_sub(started.elapsed());
        match timeout(remaining, receiver).await {
            Ok(Ok(Ok(response))) => Ok(response),
            Ok(Ok(Err(error))) => Err(error),
            Ok(Err(_)) => Err(RecorderHostError::Process(
                "Alloy recorder stopped while handling a request.".into(),
            )),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(RecorderHostError::Timeout {
                    method: method.to_string(),
                })
            }
        }
    }

    async fn mark_dead(&self, error: RecorderHostError) {
        if self.alive.swap(false, Ordering::AcqRel) {
            let mut pending = self.pending.lock().await;
            for (_, entry) in pending.drain() {
                let _ = entry
                    .sender
                    .send(Err(RecorderHostError::Process(error.to_string())));
            }
        }
    }

    async fn fail_pending(&self, message: &str) {
        self.alive.store(false, Ordering::Release);
        let mut pending = self.pending.lock().await;
        for (_, entry) in pending.drain() {
            let _ = entry
                .sender
                .send(Err(RecorderHostError::Process(message.to_string())));
        }
    }

    async fn stop(&self) -> bool {
        let _ = timeout(
            SHUTDOWN_REQUEST_TIMEOUT,
            self.request("shutdown", Value::Null, SHUTDOWN_REQUEST_TIMEOUT),
        )
        .await;
        self.alive.store(false, Ordering::Release);

        {
            let mut stdin = self.stdin.lock().await;
            let _ = stdin.shutdown().await;
        }

        self.wait_until_exited(GRACEFUL_EXIT_TIMEOUT).await;
        if self.exited.load(Ordering::Acquire) {
            self.fail_pending("Alloy recorder stopped.").await;
            return true;
        }
        self.kill_notify.notify_one();
        let exited = self.wait_until_exited(FORCED_EXIT_TIMEOUT).await;
        self.fail_pending("Alloy recorder was terminated.").await;
        exited
    }

    async fn wait_until_exited(&self, duration: Duration) -> bool {
        let deadline = Instant::now() + duration;
        while !self.exited.load(Ordering::Acquire) && Instant::now() < deadline {
            sleep(Duration::from_millis(20)).await;
        }
        self.exited.load(Ordering::Acquire)
    }
}

/// Paces agent starts. Requests and automatic respawns both start the agent
/// through `ensure_session`, which answers with the last failure instead of
/// starting another agent while that failure's retry window runs.
struct RespawnState {
    consecutive: u32,
    /// When the running agent finished starting. A crash after it ran for
    /// `respawn_streak_reset` starts a new failure streak.
    running_since: Option<Instant>,
    scheduled: bool,
    failure: Option<StartFailure>,
}

struct StartFailure {
    message: String,
    retry_at: Instant,
}

impl RespawnState {
    fn new() -> Self {
        Self {
            consecutive: 0,
            running_since: None,
            scheduled: false,
            failure: None,
        }
    }
}

struct Inner {
    options: RecorderHostOptions,
    detection_cache_path: Option<PathBuf>,
    detection_meta_path: Option<PathBuf>,
    server_origin: RwLock<Option<Url>>,
    detection_refresh_notify: Arc<Notify>,
    detection_refresh_started: AtomicBool,
    settings: RwLock<RecordingSettings>,
    status: RwLock<RecordingStatus>,
    captures: Mutex<CaptureManifest>,
    emitted_captures: Mutex<HashSet<String>>,
    events: broadcast::Sender<RecordingEvent>,
    session: Mutex<Option<Arc<Session>>>,
    start_lock: Mutex<()>,
    configure_lock: Mutex<()>,
    applied_settings: Mutex<Option<RecordingSettings>>,
    respawn: Mutex<RespawnState>,
    shutdown: AtomicBool,
    next_session_id: AtomicU64,
}

#[derive(Clone)]
pub struct RecorderHost {
    inner: Arc<Inner>,
}

impl RecorderHost {
    pub fn new(options: RecorderHostOptions) -> Result<Self, RecorderHostError> {
        fs::create_dir_all(&options.state_dir)
            .map_err(|source| io_error("Failed to create recording state folder", source))?;
        // A corrupt or rejected state file must not block startup: the user
        // could not reach the settings UI to fix it. Fall back to defaults and
        // log what was ignored.
        let settings_path = options.state_dir.join(SETTINGS_FILE);
        let settings = load_json_or_default(&settings_path)
            .and_then(|settings: RecordingSettings| validate_settings(&settings).map(|()| settings))
            .unwrap_or_else(|error| {
                log::warn!(
                    "Ignoring recording settings {}: {error}",
                    settings_path.display()
                );
                RecordingSettings::default()
            });
        let captures_path = options.state_dir.join(CAPTURES_FILE);
        let captures = load_json_or_default(&captures_path).unwrap_or_else(|error| {
            log::warn!("Ignoring capture list {}: {error}", captures_path.display());
            CaptureManifest::default()
        });
        let meta_candidate = options.cache_dir.join(GAME_DETECTION_META_FILE_NAME);
        let detection_cache_path = Some(options.cache_dir.join(GAME_DETECTION_CACHE_FILE_NAME))
            .filter(
                |path| match prepare_game_detection_cache(path, &meta_candidate) {
                    Ok(()) => true,
                    Err(error) => {
                        log::warn!(
                            "[alloy-recording-host] failed to prepare game detection cache {}: {error}",
                            path.display()
                        );
                        false
                    }
                },
            );
        let detection_meta_path = detection_cache_path.as_ref().map(|_| meta_candidate);
        let (events, _) = broadcast::channel(256);
        let status = unavailable_status(&settings, None);
        Ok(Self {
            inner: Arc::new(Inner {
                options,
                detection_cache_path,
                detection_meta_path,
                server_origin: RwLock::new(None),
                detection_refresh_notify: Arc::new(Notify::new()),
                detection_refresh_started: AtomicBool::new(false),
                settings: RwLock::new(settings),
                status: RwLock::new(status),
                captures: Mutex::new(captures),
                emitted_captures: Mutex::new(HashSet::new()),
                events,
                session: Mutex::new(None),
                start_lock: Mutex::new(()),
                configure_lock: Mutex::new(()),
                applied_settings: Mutex::new(None),
                respawn: Mutex::new(RespawnState::new()),
                shutdown: AtomicBool::new(false),
                next_session_id: AtomicU64::new(1),
            }),
        })
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<RecordingEvent> {
        self.inner.events.subscribe()
    }

    /// Sets the selected Alloy server origin used to sync the game detection
    /// catalog. Wakes the refresh task immediately when a server is selected.
    pub async fn set_server_origin(&self, origin: Option<Url>) {
        let changed = {
            let mut slot = self.inner.server_origin.write().await;
            if *slot == origin {
                false
            } else {
                *slot = origin;
                true
            }
        };
        if changed {
            start_game_detection_refresh(&self.inner);
            self.inner.detection_refresh_notify.notify_one();
        }
    }

    pub async fn get_settings(&self) -> RecordingSettings {
        self.inner.settings.read().await.clone()
    }

    /// Checks a settings payload the way `set_settings` does, without applying
    /// it. Callers with their own side effects run this first.
    pub fn validate(&self, settings: &RecordingSettings) -> Result<(), RecorderHostError> {
        validate_settings(settings)
    }

    pub async fn set_settings(
        &self,
        settings: RecordingSettings,
    ) -> Result<RecordingSettings, RecorderHostError> {
        validate_settings(&settings)?;
        // Holding the lock across the write keeps two saves from sharing the
        // temporary file and the file in step with the settings in memory.
        let mut current = self.inner.settings.write().await;
        write_json_off_worker(
            self.inner.options.state_dir.join(SETTINGS_FILE),
            settings.clone(),
        )
        .await?;
        *current = settings.clone();
        drop(current);
        *self.inner.applied_settings.lock().await = None;
        // New settings may fix what made the last start fail; let the next
        // request try them at once.
        self.inner.respawn.lock().await.failure = None;
        self.refresh_status_settings(&settings).await;
        let _ = self.inner.events.send(RecordingEvent::Status {
            status: self.get_status().await,
        });
        Ok(settings)
    }

    pub async fn get_status(&self) -> RecordingStatus {
        self.inner.status.read().await.clone()
    }

    pub async fn configure(&self) -> Result<RecordingStatus, RecorderHostError> {
        let settings = self.get_settings().await;
        self.configure_with_settings(&settings).await
    }

    pub async fn configure_with_settings(
        &self,
        settings: &RecordingSettings,
    ) -> Result<RecordingStatus, RecorderHostError> {
        validate_settings(settings)?;
        let _configure = self.inner.configure_lock.lock().await;
        let session = self.ensure_session().await?;
        if self
            .inner
            .applied_settings
            .lock()
            .await
            .as_ref()
            .is_some_and(|applied| applied == settings)
        {
            let response = session
                .request("status", Value::Null, REQUEST_TIMEOUT)
                .await?;
            let status: RecordingStatus = decode_response(response, "status")?;
            self.apply_status(status.clone()).await;
            return Ok(status);
        }
        let response = session
            .request(
                "configure",
                configure_params(&self.inner.options, settings)?,
                CONFIGURE_TIMEOUT,
            )
            .await?;
        let status: RecordingStatus = decode_response(response, "configure")?;
        self.apply_status(status.clone()).await;
        *self.inner.applied_settings.lock().await = Some(settings.clone());
        Ok(status)
    }

    pub async fn restart(&self) -> Result<RecordingStatus, RecorderHostError> {
        self.inner.shutdown.store(true, Ordering::Release);
        self.stop_current_session().await;
        *self.inner.respawn.lock().await = RespawnState::new();
        *self.inner.applied_settings.lock().await = None;
        self.inner.shutdown.store(false, Ordering::Release);
        self.inner.detection_refresh_notify.notify_one();
        self.configure().await
    }

    pub async fn shutdown(&self) -> bool {
        self.inner.shutdown.store(true, Ordering::Release);
        self.inner.detection_refresh_notify.notify_waiters();
        self.stop_current_session().await
    }

    pub async fn list_game_processes(
        &self,
    ) -> Result<Vec<RecordingGameProcess>, RecorderHostError> {
        let result = self
            .request_value("listGameProcesses", Value::Null, REQUEST_TIMEOUT)
            .await?;
        decode_value(result, "listGameProcesses")
    }

    pub async fn list_displays(&self) -> Result<Vec<RecordingDisplay>, RecorderHostError> {
        let result = self
            .request_value("listDisplays", Value::Null, REQUEST_TIMEOUT)
            .await?;
        decode_value(result, "listDisplays")
    }

    pub async fn save_replay_clip(
        &self,
        request: SaveReplayClipRequest,
    ) -> Result<RecordingActionResult, RecorderHostError> {
        if request.duration_seconds == 0 || request.duration_seconds > 600 {
            return Err(RecorderHostError::InvalidRequest(
                "Replay duration must be between 1 and 600 seconds.".into(),
            ));
        }
        let result = self
            .request_value(
                "saveReplayClip",
                serde_json::to_value(request)
                    .map_err(|source| json_error("Failed to encode replay request", source))?,
                REQUEST_TIMEOUT,
            )
            .await?;
        let result: RecordingActionResult = decode_value(result, "saveReplayClip")?;
        self.remember_action_capture(&result).await?;
        Ok(result)
    }

    pub async fn save_screenshot(&self) -> Result<RecordingActionResult, RecorderHostError> {
        let _session = self.ensure_session().await?;
        let result = self
            .request_value("saveScreenshot", Value::Null, REQUEST_TIMEOUT)
            .await?;
        let result: RecordingActionResult = decode_value(result, "saveScreenshot")?;
        self.remember_action_capture(&result).await?;
        Ok(result)
    }

    pub async fn subscribe_audio_levels(&self) -> Result<(), RecorderHostError> {
        let result = self
            .request_value("subscribeAudioLevels", Value::Null, REQUEST_TIMEOUT)
            .await?;
        ensure_null_result(result, "subscribeAudioLevels")
    }

    pub async fn stop_audio_levels(&self) -> Result<(), RecorderHostError> {
        let result = self
            .request_value("stopAudioLevels", Value::Null, REQUEST_TIMEOUT)
            .await?;
        ensure_null_result(result, "stopAudioLevels")
    }

    pub async fn play_notification_sound(
        &self,
        request: PlayNotificationSoundRequest,
    ) -> Result<(), RecorderHostError> {
        if request.path.trim().is_empty() || request.path.contains('\0') {
            return Err(RecorderHostError::InvalidRequest(
                "Notification sound path must be non-empty.".into(),
            ));
        }
        if !request.volume.is_finite() || !(0.0..=1.0).contains(&request.volume) {
            return Err(RecorderHostError::InvalidRequest(
                "Notification sound volume must be between 0 and 1.".into(),
            ));
        }
        let result = self
            .request_value(
                "playNotificationSound",
                serde_json::to_value(request)
                    .map_err(|source| json_error("Failed to encode sound request", source))?,
                REQUEST_TIMEOUT,
            )
            .await?;
        ensure_null_result(result, "playNotificationSound")
    }

    pub async fn storage_info(&self) -> Result<RecordingStorageInfo, RecorderHostError> {
        let settings = self.get_settings().await;
        let folder = effective_output_folder(&self.inner.options, &settings);
        // Summing the captures walks the whole output folder.
        off_worker(move || {
            fs::create_dir_all(&folder).map_err(|source| {
                io_error(
                    format!("Failed to create capture folder {}", folder.display()),
                    source,
                )
            })?;
            let total_bytes = total_space(&folder).map_err(|source| {
                io_error(
                    format!("Failed to read disk size for {}", folder.display()),
                    source,
                )
            })?;
            let available_bytes = available_space(&folder).map_err(|source| {
                io_error(
                    format!("Failed to read free disk space for {}", folder.display()),
                    source,
                )
            })?;
            Ok(RecordingStorageInfo {
                output_folder: folder.to_string_lossy().into_owned(),
                total_bytes,
                used_bytes: total_bytes.saturating_sub(available_bytes),
                available_bytes,
                clips_bytes: sum_capture_bytes(&folder),
            })
        })
        .await?
    }

    pub async fn captures(&self) -> Vec<RecordingCapture> {
        self.inner.captures.lock().await.captures.clone()
    }

    pub async fn remove_capture(&self, id: &str) -> Result<bool, RecorderHostError> {
        let mut manifest = self.inner.captures.lock().await;
        let before = manifest.captures.len();
        manifest.captures.retain(|capture| capture.id != id);
        if manifest.captures.len() == before {
            return Ok(false);
        }
        write_json_off_worker(
            self.inner.options.state_dir.join(CAPTURES_FILE),
            manifest.clone(),
        )
        .await?;
        Ok(true)
    }

    /// Mark a capture complete after the capture library has persisted it.
    ///
    /// The recorder manifest is the recovery queue for raw captures. Keep the
    /// entry until the caller confirms that finalization and library storage
    /// both succeeded.
    pub async fn complete_capture(
        &self,
        capture: RecordingCapture,
    ) -> Result<(), RecorderHostError> {
        let mut manifest = self.inner.captures.lock().await;
        let original = manifest.clone();
        let before = manifest.captures.len();
        manifest
            .captures
            .retain(|pending| !captures_match(pending, &capture));
        if manifest.captures.len() != before
            && let Err(error) = write_json_off_worker(
                self.inner.options.state_dir.join(CAPTURES_FILE),
                manifest.clone(),
            )
            .await
        {
            *manifest = original;
            return Err(error);
        }
        Ok(())
    }

    async fn ensure_session(&self) -> Result<Arc<Session>, RecorderHostError> {
        ensure_session(&self.inner).await
    }

    async fn request_value(
        &self,
        method: &str,
        params: Value,
        request_timeout: Duration,
    ) -> Result<Value, RecorderHostError> {
        let session = self.ensure_session().await?;
        let response = session.request(method, params, request_timeout).await?;
        if let Some(status) = response.status.as_ref() {
            self.apply_status(status.clone()).await;
        }
        decode_response(response, method)
    }

    async fn remember_action_capture(
        &self,
        result: &RecordingActionResult,
    ) -> Result<(), RecorderHostError> {
        self.apply_status(result.status.clone()).await;
        if let Some(capture) = &result.capture {
            self.remember_capture(capture.clone()).await?;
        }
        Ok(())
    }

    async fn remember_capture(&self, capture: RecordingCapture) -> Result<(), RecorderHostError> {
        remember_capture_inner(&self.inner, capture).await
    }

    async fn apply_status(&self, status: RecordingStatus) {
        apply_status_inner(&self.inner, status).await;
    }

    async fn refresh_status_settings(&self, settings: &RecordingSettings) {
        let mut status = self.inner.status.write().await;
        status.available_audio_applications = settings.audio_applications.clone();
    }

    async fn stop_current_session(&self) -> bool {
        let session = self.inner.session.lock().await.take();
        match session {
            Some(session) => session.stop().await,
            None => true,
        }
    }
}

async fn ensure_session(inner: &Arc<Inner>) -> Result<Arc<Session>, RecorderHostError> {
    if inner.shutdown.load(Ordering::Acquire) {
        return Err(RecorderHostError::Shutdown);
    }
    if let Some(session) = inner.session.lock().await.clone()
        && session.is_alive()
    {
        return Ok(session);
    }

    let _start = inner.start_lock.lock().await;
    if inner.shutdown.load(Ordering::Acquire) {
        return Err(RecorderHostError::Shutdown);
    }
    if let Some(session) = inner.session.lock().await.clone()
        && session.is_alive()
    {
        return Ok(session);
    }

    if let Some(failure) = inner.respawn.lock().await.failure.as_ref()
        && Instant::now() < failure.retry_at
    {
        return Err(RecorderHostError::StartBackoff(failure.message.clone()));
    }

    start_game_detection_refresh(inner);
    let session = match Session::spawn(inner).await {
        Ok(session) => session,
        Err(error) => {
            // A missing agent is a setup problem, not a failure of a running one.
            let backend = if matches!(error, RecorderHostError::MissingExecutable(_)) {
                RecordingBackendState::Missing
            } else {
                RecordingBackendState::Error
            };
            set_stopped_status(inner, backend, error.to_string()).await;
            record_start_failure(inner, error.to_string()).await;
            return Err(error);
        }
    };
    *inner.session.lock().await = Some(Arc::clone(&session));

    let startup = async {
        let version_value = session
            .request("version", Value::Null, REQUEST_TIMEOUT)
            .await
            .map_err(|error| error.to_string())?;
        let version: SidecarVersion =
            decode_response(version_value, "version").map_err(|error| error.to_string())?;
        if version.name != AGENT_NAME || version.protocol_version != AGENT_PROTOCOL_VERSION {
            return Err(format!(
                "Incompatible Alloy agent {} protocol {}; expected {} protocol {}.",
                version.name, version.protocol_version, AGENT_NAME, AGENT_PROTOCOL_VERSION
            ));
        }
        let settings = inner.settings.read().await.clone();
        let config =
            configure_params(&inner.options, &settings).map_err(|error| error.to_string())?;
        let configure_value = session
            .request("configure", config, CONFIGURE_TIMEOUT)
            .await
            .map_err(|error| error.to_string())?;
        let status: RecordingStatus =
            decode_response(configure_value, "configure").map_err(|error| error.to_string())?;
        apply_status_inner(inner, status).await;
        *inner.applied_settings.lock().await = Some(settings);
        Ok::<(), String>(())
    }
    .await;

    // An agent that dies during startup also reaches `process_exited`.
    // Whichever side removes the session counts the failure, so one crash is
    // counted once and a failure `process_exited` recorded is not cleared.
    if let Err(message) = startup {
        let removed = {
            let mut current = inner.session.lock().await;
            if current
                .as_ref()
                .is_some_and(|current| current.id == session.id)
            {
                current.take();
                true
            } else {
                false
            }
        };
        session.stop().await;
        let error = RecorderHostError::Protocol(message.clone());
        if removed {
            set_stopped_status(inner, RecordingBackendState::Error, message).await;
            record_start_failure(inner, error.to_string()).await;
            schedule_respawn(inner);
        }
        return Err(error);
    }
    {
        let current = inner.session.lock().await;
        if current
            .as_ref()
            .is_none_or(|current| current.id != session.id)
        {
            return Err(RecorderHostError::Process(
                "Alloy recorder exited during startup.".into(),
            ));
        }
        let mut respawn = inner.respawn.lock().await;
        respawn.running_since = Some(Instant::now());
        respawn.failure = None;
    }
    Ok(session)
}

/// Counts a failed start or an unexpected exit and opens a retry window that
/// doubles with each consecutive failure, up to `MAX_RESPAWN_BACKOFF`.
async fn record_start_failure(inner: &Arc<Inner>, message: String) {
    let mut respawn = inner.respawn.lock().await;
    if respawn
        .running_since
        .take()
        .is_some_and(|since| since.elapsed() >= RESPAWN_STREAK_RESET)
    {
        respawn.consecutive = 0;
    }
    respawn.consecutive = respawn.consecutive.saturating_add(1);
    let wait = RESPAWN_DELAY
        .saturating_mul(1 << (respawn.consecutive - 1).min(16))
        .min(MAX_RESPAWN_BACKOFF);
    log::warn!(
        "[alloy-recording-host] recorder start failed ({} in a row); next start in {}s: {message}",
        respawn.consecutive,
        wait.as_secs()
    );
    respawn.failure = Some(StartFailure {
        message,
        retry_at: Instant::now() + wait,
    });
}

async fn wait_for_exit(mut child: Child, session: Arc<Session>, inner: Weak<Inner>) {
    let result = tokio::select! {
        result = child.wait() => result,
        _ = session.kill_notify.notified() => {
            let _ = child.kill().await;
            child.wait().await
        }
    };
    session.exited.store(true, Ordering::Release);
    session.alive.store(false, Ordering::Release);
    let message = match result {
        Ok(status) if status.success() => "Alloy agent exited.".to_string(),
        Ok(status) => format!("Alloy agent exited with {status}."),
        Err(error) => format!("Alloy agent process wait failed: {error}"),
    };
    session.fail_pending(&message).await;
    if let Some(inner) = inner.upgrade() {
        process_exited(&inner, session.id, message).await;
    }
}

enum BoundedLine {
    Eof,
    Oversized,
    Line(String),
}

/// Reads one line without buffering more than `MAX_LINE_BYTES` of it. A line
/// that runs past the limit is reported as oversized while its tail is still
/// in the stream; `discard_line_tail` drops the rest.
async fn read_bounded_line<R>(reader: &mut R) -> io::Result<BoundedLine>
where
    R: AsyncBufRead + Unpin,
{
    let mut buffer = Vec::new();
    let count = reader
        .take(MAX_LINE_BYTES as u64 + 1)
        .read_until(b'\n', &mut buffer)
        .await?;
    if count == 0 {
        return Ok(BoundedLine::Eof);
    }
    if count > MAX_LINE_BYTES {
        return Ok(BoundedLine::Oversized);
    }
    let line = String::from_utf8(buffer)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(BoundedLine::Line(line))
}

async fn discard_line_tail<R>(reader: &mut R) -> io::Result<()>
where
    R: AsyncBufRead + Unpin,
{
    let mut chunk = Vec::with_capacity(64 * 1024);
    loop {
        chunk.clear();
        let count = reader.take(64 * 1024).read_until(b'\n', &mut chunk).await?;
        if count == 0 || chunk.last() == Some(&b'\n') {
            return Ok(());
        }
    }
}

async fn read_stdout<R>(stdout: R, session: Arc<Session>, inner: Weak<Inner>)
where
    R: AsyncRead + Unpin,
{
    let mut reader = BufReader::new(stdout);
    loop {
        let line = match read_bounded_line(&mut reader).await {
            Ok(BoundedLine::Line(line)) => line,
            Ok(BoundedLine::Eof) => break,
            Ok(BoundedLine::Oversized) => {
                session
                    .fail_pending("Alloy agent sent an oversized protocol line.")
                    .await;
                if inner.upgrade().is_some() {
                    let _ = session.stop().await;
                }
                break;
            }
            Err(error) => {
                session
                    .fail_pending(&format!("Alloy agent stdout failed: {error}"))
                    .await;
                break;
            }
        };
        let Some(inner) = inner.upgrade() else {
            break;
        };
        handle_line(&inner, &session, line.trim_end_matches(['\r', '\n'])).await;
    }
}

async fn read_stderr<R>(stderr: R)
where
    R: AsyncRead + Unpin,
{
    let mut reader = BufReader::new(stderr);
    loop {
        let line = match read_bounded_line(&mut reader).await {
            Ok(BoundedLine::Line(line)) => line,
            Ok(BoundedLine::Eof) => break,
            Ok(BoundedLine::Oversized) => {
                log::warn!("[alloy-agent] discarded oversized stderr line");
                if discard_line_tail(&mut reader).await.is_err() {
                    break;
                }
                continue;
            }
            Err(error) => {
                log::warn!("[alloy-agent] stderr read failed: {error}");
                break;
            }
        };
        let message = line.trim();
        if message.is_empty() {
            continue;
        }
        // The agent forwards OBS log output at every level. Debug output
        // stays out of the log file; errors and warnings log as warnings.
        match message
            .strip_prefix("[obs] ")
            .and_then(|rest| rest.split_once(": "))
            .map(|(level, _)| level)
        {
            Some("debug") => log::debug!("[alloy-agent] {message}"),
            Some("error" | "warning") => log::warn!("[alloy-agent] {message}"),
            _ => log::info!("[alloy-agent] {message}"),
        }
    }
}

async fn handle_line(inner: &Arc<Inner>, session: &Arc<Session>, line: &str) {
    if line.trim().is_empty() {
        return;
    }
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            log::warn!("[alloy-agent] invalid protocol JSON: {error}");
            return;
        }
    };

    if value.get("event").is_some() {
        match serde_json::from_value::<EventEnvelope>(value) {
            Ok(envelope) => handle_event(inner, envelope.event).await,
            Err(error) => log::warn!("[alloy-agent] invalid event: {error}"),
        }
        return;
    }

    if value.get("id").is_some() {
        // serde reads `"result": null` as `None`, the same as an omitted
        // result. Requests with nothing to return answer null, so keep it.
        let has_result = value.get("result").is_some();
        let mut response = match serde_json::from_value::<WireResponse>(value) {
            Ok(response) => response,
            Err(error) => {
                log::warn!("[alloy-agent] invalid response: {error}");
                return;
            }
        };
        if response.id == 0 {
            log::warn!("[alloy-agent] ignored response with id 0");
            return;
        }
        if has_result && response.result.is_none() {
            response.result = Some(Value::Null);
        }
        let pending = session.pending.lock().await.remove(&response.id);
        if let Some(pending) = pending {
            let _ = pending.sender.send(Ok(response));
        }
        return;
    }

    log::warn!("[alloy-agent] ignored unknown protocol message");
}

async fn handle_event(inner: &Arc<Inner>, event: RecordingEvent) {
    if let Some(capture) = event_capture(&event) {
        if !begin_capture_event(inner, capture).await {
            return;
        }
        if let Err(error) = remember_capture_inner(inner, capture.clone()).await {
            log::warn!("[alloy-recording-host] failed to persist capture: {error}");
            forget_capture_event(inner, capture).await;
            return;
        }
    }
    // The event itself carries its status to the app.
    if let Some(status) = event_status(&event) {
        *inner.status.write().await = status.clone();
    }
    let _ = inner.events.send(event);
}

async fn begin_capture_event(inner: &Arc<Inner>, capture: &RecordingCapture) -> bool {
    let keys = capture_identity_keys(capture);
    let mut emitted = inner.emitted_captures.lock().await;
    if keys.iter().any(|key| emitted.contains(key)) {
        return false;
    }
    emitted.extend(keys);
    true
}

async fn forget_capture_event(inner: &Arc<Inner>, capture: &RecordingCapture) {
    let mut emitted = inner.emitted_captures.lock().await;
    for key in capture_identity_keys(capture) {
        emitted.remove(&key);
    }
}

fn capture_identity_keys(capture: &RecordingCapture) -> Vec<String> {
    let mut keys = Vec::with_capacity(2);
    if !capture.id.is_empty() {
        keys.push(format!("id:{}", capture.id));
    }
    if !capture.filename.is_empty() {
        keys.push(format!("filename:{}", capture.filename));
    }
    keys
}

fn captures_match(left: &RecordingCapture, right: &RecordingCapture) -> bool {
    (!left.id.is_empty() && left.id == right.id)
        || (!left.filename.is_empty() && left.filename == right.filename)
}

/// Takes a status from an answer, a heartbeat or the host itself. Only the
/// agent's events reach the app on their own, so a change goes out as a
/// `Status` event: the configure that starts an agent reports its encoders
/// and devices this way.
async fn apply_status_inner(inner: &Arc<Inner>, status: RecordingStatus) {
    {
        let mut current = inner.status.write().await;
        if *current == status {
            return;
        }
        current.clone_from(&status);
    }
    let _ = inner.events.send(RecordingEvent::Status { status });
}

async fn heartbeat(session: Arc<Session>, inner: Weak<Inner>) {
    loop {
        sleep(HEARTBEAT_INTERVAL).await;
        if !session.is_alive() {
            return;
        }
        let result = session
            .request("status", Value::Null, REQUEST_TIMEOUT)
            .await;
        let Ok(response) = result else {
            if inner.upgrade().is_some() {
                let _ = session.stop().await;
            }
            return;
        };
        if !response.ok {
            if inner.upgrade().is_some() {
                let _ = session.stop().await;
            }
            return;
        }
        if response.result.is_none() && response.status.is_none() {
            if inner.upgrade().is_some() {
                let _ = session.stop().await;
            }
            return;
        }
        if let Some(inner) = inner.upgrade() {
            if let Some(status) = response.status {
                apply_status_inner(&inner, status).await;
            } else if let Some(result) = response.result
                && let Ok(status) = serde_json::from_value::<RecordingStatus>(result)
            {
                apply_status_inner(&inner, status).await;
            }
        }
    }
}

async fn process_exited(inner: &Arc<Inner>, session_id: u64, message: String) {
    let removed = {
        let mut current = inner.session.lock().await;
        if current
            .as_ref()
            .is_some_and(|session| session.id == session_id)
        {
            current.take();
            true
        } else {
            false
        }
    };
    if !removed {
        return;
    }
    *inner.applied_settings.lock().await = None;
    set_stopped_status(inner, RecordingBackendState::Error, message.clone()).await;
    record_start_failure(inner, message).await;
    schedule_respawn(inner);
}

/// Starts the agent again once the current failure's retry window ends. After
/// `max_consecutive_respawns` failures in a row it stops trying on its own;
/// requests can still start the agent once per retry window.
fn schedule_respawn(inner: &Arc<Inner>) {
    let weak = Arc::downgrade(inner);
    tokio::spawn(async move {
        {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.shutdown.load(Ordering::Acquire) || !inner.options.executable.is_file() {
                return;
            }
            let mut state = inner.respawn.lock().await;
            if state.consecutive > MAX_CONSECUTIVE_RESPAWNS || state.scheduled {
                return;
            }
            state.scheduled = true;
        }
        // A request can fail another start meanwhile and move the window, so
        // wait for whichever window is current. Only a weak reference is held
        // while waiting.
        loop {
            let retry_at = {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let state = inner.respawn.lock().await;
                state.failure.as_ref().map(|failure| failure.retry_at)
            };
            match retry_at {
                Some(retry_at) if Instant::now() < retry_at => {
                    tokio::time::sleep_until(retry_at.into()).await;
                }
                _ => break,
            }
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        inner.respawn.lock().await.scheduled = false;
        if inner.shutdown.load(Ordering::Acquire) {
            return;
        }
        if let Err(error) = ensure_session(&inner).await {
            log::warn!("[alloy-recording-host] recorder respawn failed: {error}");
        }
    });
}

/// Reports that no agent is running, and why, so the settings say it.
async fn set_stopped_status(inner: &Arc<Inner>, backend: RecordingBackendState, message: String) {
    let mut status = inner.status.read().await.clone();
    status.backend = backend;
    status.replay_active = false;
    status.active_game = None;
    status.active_game_detail = None;
    status.active_display = None;
    status.message = Some(message);
    apply_status_inner(inner, status).await;
}

async fn remember_capture_inner(
    inner: &Arc<Inner>,
    capture: RecordingCapture,
) -> Result<(), RecorderHostError> {
    let mut manifest = inner.captures.lock().await;
    let original = manifest.clone();
    if let Some(existing) = manifest
        .captures
        .iter_mut()
        .find(|entry| entry.id == capture.id || entry.filename == capture.filename)
    {
        *existing = capture;
    } else {
        manifest.captures.push(capture);
    }
    // The write stays under the lock so two captures never race each other
    // to the file, but it runs off the worker that reads the agent's stdout.
    if let Err(error) = write_json_off_worker(
        inner.options.state_dir.join(CAPTURES_FILE),
        manifest.clone(),
    )
    .await
    {
        *manifest = original;
        return Err(error);
    }
    Ok(())
}

fn decode_response<T: DeserializeOwned>(
    response: WireResponse,
    method: &str,
) -> Result<T, RecorderHostError> {
    if !response.ok {
        return Err(RecorderHostError::Process(
            response
                .error
                .unwrap_or_else(|| format!("Alloy agent {method} failed.")),
        ));
    }
    let value = response.result.ok_or_else(|| {
        RecorderHostError::Protocol(format!("Alloy agent {method} response omitted result."))
    })?;
    serde_json::from_value(value)
        .map_err(|source| json_error(format!("Invalid {method} response"), source))
}

fn decode_value<T: DeserializeOwned>(value: Value, method: &str) -> Result<T, RecorderHostError> {
    serde_json::from_value(value)
        .map_err(|source| json_error(format!("Invalid {method} response"), source))
}

fn ensure_null_result(value: Value, method: &str) -> Result<(), RecorderHostError> {
    if value.is_null() {
        Ok(())
    } else {
        Err(RecorderHostError::Protocol(format!(
            "Alloy agent {method} response was not null."
        )))
    }
}

fn validate_settings(settings: &RecordingSettings) -> Result<(), RecorderHostError> {
    if !(15..=600).contains(&settings.replay_buffer_seconds)
        || !settings.replay_buffer_seconds.is_multiple_of(15)
    {
        return Err(RecorderHostError::InvalidSettings(
            "replayBufferSeconds must be 15..600 in 15 second steps.".into(),
        ));
    }
    for (name, fps) in [
        ("fps", settings.fps),
        ("customQuality.fps", settings.custom_quality.fps),
    ] {
        if !matches!(fps, 30 | 60 | 120) {
            return Err(RecorderHostError::InvalidSettings(format!(
                "{name} must be 30, 60, or 120."
            )));
        }
    }
    for (name, bitrate) in [
        ("bitrate", settings.bitrate.0.as_str()),
        (
            "customQuality.bitrate",
            settings.custom_quality.bitrate.0.as_str(),
        ),
    ] {
        if bitrate != "auto"
            && (bitrate.parse::<u32>().is_err()
                || !matches!(bitrate.parse::<u32>(), Ok(value) if (5..=50).contains(&value) && value % 5 == 0))
        {
            return Err(RecorderHostError::InvalidSettings(format!(
                "{name} must be auto or a 5..50 Mbps step."
            )));
        }
    }
    if settings.gpu.trim().is_empty() || settings.gpu.contains('\0') {
        return Err(RecorderHostError::InvalidSettings(
            "gpu must be a non-empty identifier.".into(),
        ));
    }
    for device in &settings.audio_devices {
        validate_audio_volume(device.volume, "audioDevices")?;
        validate_non_empty(&device.id, "audioDevices.id")?;
        validate_non_empty(&device.label, "audioDevices.label")?;
    }
    for application in &settings.audio_applications {
        validate_audio_volume(application.volume, "audioApplications")?;
        validate_non_empty(&application.id, "audioApplications.id")?;
        validate_non_empty(&application.name, "audioApplications.name")?;
    }
    for game in settings.allowed_games.iter().chain(&settings.denied_games) {
        validate_non_empty(&game.id, "allowedGames.id")?;
        validate_non_empty(&game.name, "allowedGames.name")?;
        if game.executable.is_none() && game.path.is_none() && game.window_class.is_none() {
            return Err(RecorderHostError::InvalidSettings(
                "Each allowed game needs executable, path, or windowClass.".into(),
            ));
        }
    }
    validate_sound(&settings.notification_sounds.replay_buffer_started)?;
    validate_sound(&settings.notification_sounds.clip_saved)?;
    if !settings.output_folder.is_empty() && !settings.output_folder.contains('\0') {
        let path = Path::new(&settings.output_folder);
        if !path.is_absolute() {
            return Err(RecorderHostError::InvalidSettings(
                "outputFolder must be an absolute path.".into(),
            ));
        }
    } else if settings.output_folder.contains('\0') {
        return Err(RecorderHostError::InvalidSettings(
            "outputFolder contains a NUL byte.".into(),
        ));
    }
    Ok(())
}

fn validate_audio_volume(volume: u32, field: &str) -> Result<(), RecorderHostError> {
    if volume > 100 {
        Err(RecorderHostError::InvalidSettings(format!(
            "{field}.volume must be between 0 and 100."
        )))
    } else {
        Ok(())
    }
}

fn validate_sound(sound: &RecordingNotificationSoundSettings) -> Result<(), RecorderHostError> {
    validate_audio_volume(sound.volume, "notificationSounds")?;
    if sound.path.contains('\0') {
        return Err(RecorderHostError::InvalidSettings(
            "notification sound path contains a NUL byte.".into(),
        ));
    }
    Ok(())
}

fn validate_non_empty(value: &str, field: &str) -> Result<(), RecorderHostError> {
    if value.trim().is_empty() || value.contains('\0') {
        Err(RecorderHostError::InvalidSettings(format!(
            "{field} must be non-empty."
        )))
    } else {
        Ok(())
    }
}

/// The `configure` request: the settings and the folders the agent works in,
/// which are created first.
fn configure_params(
    options: &RecorderHostOptions,
    settings: &RecordingSettings,
) -> Result<Value, RecorderHostError> {
    let output_folder = effective_output_folder(options, settings);
    let agent_state_folder = options.agent_state_folder();
    fs::create_dir_all(&output_folder).map_err(|source| {
        io_error(
            format!(
                "Failed to create capture folder {}",
                output_folder.display()
            ),
            source,
        )
    })?;
    fs::create_dir_all(&agent_state_folder)
        .map_err(|source| io_error("Failed to create recorder state folder", source))?;
    fs::create_dir_all(&options.replay_scratch_folder)
        .map_err(|source| io_error("Failed to create replay scratch folder", source))?;
    Ok(json!({
        "settings": settings,
        "agentStateFolder": agent_state_folder,
        "outputFolder": output_folder,
        "replayScratchFolder": options.replay_scratch_folder,
        "obsRuntimeDir": options.obs_runtime_dir,
    }))
}

fn effective_output_folder(options: &RecorderHostOptions, settings: &RecordingSettings) -> PathBuf {
    if settings.output_folder.trim().is_empty() {
        options.output_folder.clone()
    } else {
        PathBuf::from(&settings.output_folder)
    }
}

fn load_json_or_default<T>(path: &Path) -> Result<T, RecorderHostError>
where
    T: DeserializeOwned + Default,
{
    match fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents)
            .map_err(|source| json_error(format!("Failed to read {}", path.display()), source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(source) => Err(io_error(
            format!("Failed to read {}", path.display()),
            source,
        )),
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), RecorderHostError> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|source| json_error(format!("Failed to encode {}", path.display()), source))?;
    bytes.push(b'\n');
    write_bytes_atomic(path, &bytes)
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), RecorderHostError> {
    // Each write gets its own temporary file, so two writes that overlap can
    // never interleave their bytes in one file.
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or_else(|| {
        RecorderHostError::Process(format!("No parent folder for {}", path.display()))
    })?;
    fs::create_dir_all(parent)
        .map_err(|source| io_error(format!("Failed to create {}", parent.display()), source))?;
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    {
        let mut file = File::create(&temp)
            .map_err(|source| io_error(format!("Failed to create {}", temp.display()), source))?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|source| io_error(format!("Failed to write {}", temp.display()), source))?;
    }
    if let Err(source) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(io_error(
            format!("Failed to replace {}", path.display()),
            source,
        ));
    }
    Ok(())
}

fn sum_capture_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else {
                return 0;
            };
            if metadata.is_dir() {
                return sum_capture_bytes(&path);
            }
            if !metadata.is_file() {
                return 0;
            }
            if is_media(&path) { metadata.len() } else { 0 }
        })
        .sum()
}

fn prepare_game_detection_cache(path: &Path, meta_path: &Path) -> Result<(), RecorderHostError> {
    let parent = path.parent().ok_or_else(|| {
        RecorderHostError::Process(format!(
            "No parent folder for game detection cache {}",
            path.display()
        ))
    })?;
    fs::create_dir_all(parent)
        .map_err(|source| io_error(format!("Failed to create {}", parent.display()), source))?;
    // Clean up the legacy Discord cache file left by older releases.
    let _ = fs::remove_file(parent.join(LEGACY_DISCORD_CACHE_FILE_NAME));
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(RecorderHostError::Process(format!(
            "Game detection cache path is not a file: {}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // Clear any orphaned meta file so a stale ETag cannot outlive the
            // deleted cache file and elicit 304s against an empty catalog.
            let _ = fs::remove_file(meta_path);
            write_json_atomic(path, &GameDetectionCatalog::empty())
        }
        Err(source) => Err(io_error(
            format!("Failed to inspect {}", path.display()),
            source,
        )),
    }
}

fn start_game_detection_refresh(inner: &Arc<Inner>) {
    // Only the recorders on Windows and Linux read the catalog.
    if !cfg!(any(windows, target_os = "linux"))
        || inner.detection_cache_path.is_none()
        || inner.detection_meta_path.is_none()
        || inner.detection_refresh_started.swap(true, Ordering::AcqRel)
    {
        return;
    }

    let weak = Arc::downgrade(inner);
    let path = inner.detection_cache_path.clone().expect("checked above");
    let meta_path = inner.detection_meta_path.clone().expect("checked above");
    tokio::spawn(async move {
        loop {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let notify = Arc::clone(&inner.detection_refresh_notify);
            let mut next_delay = GAME_DETECTION_REFRESH_INTERVAL;
            if !inner.shutdown.load(Ordering::Acquire) {
                let origin = inner.server_origin.read().await.clone();
                if let Some(origin) = origin {
                    match refresh_game_detection_cache(&origin, &path, &meta_path).await {
                        Ok(DetectionRefreshOutcome::Fresh) => {}
                        Ok(DetectionRefreshOutcome::RetrySoon) => {
                            next_delay = GAME_DETECTION_RETRY_INTERVAL;
                        }
                        Err(error) => {
                            log::warn!(
                                "[alloy-recording-host] failed to refresh game detection catalog: {error}"
                            );
                            next_delay = GAME_DETECTION_RETRY_INTERVAL;
                        }
                    }
                }
            }
            drop(inner);
            tokio::select! {
                _ = sleep(next_delay) => {}
                _ = notify.notified() => {}
            }
        }
    });
}

async fn refresh_game_detection_cache(
    origin: &Url,
    path: &Path,
    meta_path: &Path,
) -> Result<DetectionRefreshOutcome, String> {
    let origin_key = origin.as_str().to_string();
    let cached_path = path.to_path_buf();
    let cached_meta_path = meta_path.to_path_buf();
    let (has_non_empty_cache, existing_meta) = off_worker(move || {
        let has_games = fs::read(&cached_path)
            .ok()
            .and_then(|bytes| GameDetectionCatalog::parse_bytes(&bytes).ok())
            .is_some_and(|catalog| !catalog.games.is_empty());
        if !has_games {
            return (false, None);
        }
        (true, read_detection_cache_meta(&cached_meta_path))
    })
    .await
    .map_err(|error| error.to_string())?;

    let now_seconds = now_unix_seconds();
    if has_non_empty_cache
        && let Some(meta) = existing_meta.as_ref()
        && meta.origin == origin_key
        && now_seconds >= meta.fetched_at_unix_seconds
        && now_seconds - meta.fetched_at_unix_seconds < GAME_DETECTION_CACHE_TTL_SECONDS
    {
        return Ok(DetectionRefreshOutcome::Fresh);
    }

    let server = crate::server::Server::new(origin.as_str())?;
    let url = server
        .origin
        .join(GAME_DETECTION_API_PATH)
        .map_err(|error| format!("invalid game detection URL: {error}"))?;
    let mut request = server
        .client
        .get(url)
        .timeout(GAME_DETECTION_FETCH_TIMEOUT)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::ACCEPT_ENCODING, "gzip");
    if has_non_empty_cache
        && let Some(meta) = existing_meta.as_ref()
        && meta.origin == origin_key
        && let Some(etag) = meta.etag.as_deref()
    {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }

    let response = request
        .send()
        .await
        .map_err(|error| format!("game detection catalog request failed: {error}"))?;

    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        if !has_non_empty_cache {
            return Err("server returned 304 Not Modified without a populated local cache".into());
        }
        let etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .or_else(|| existing_meta.and_then(|meta| meta.etag));
        let meta = GameDetectionCacheMeta {
            origin: origin_key,
            etag,
            fetched_at_unix_seconds: now_seconds,
        };
        write_json_off_worker(meta_path.to_path_buf(), meta)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(DetectionRefreshOutcome::Fresh);
    }

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(
            "server does not expose /api/desktop/game-detections; update the Alloy server to enable automatic game detection"
                .into(),
        );
    }

    if response.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
        return Err("server game detection catalog upstream is temporarily unavailable".into());
    }

    if !response.status().is_success() {
        return Err(format!(
            "game detection catalog request failed with HTTP {}",
            response.status()
        ));
    }

    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let no_store = response
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("no-store"));
    let is_gzip = response
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("gzip"))
        });

    // Never replace a populated cached catalog with an overrides-only fallback
    // while the server cannot reach Discord.
    if no_store && has_non_empty_cache {
        log::warn!(
            "[alloy-recording-host] server returned a fallback game detection catalog; keeping existing cached catalog"
        );
        return Ok(DetectionRefreshOutcome::RetrySoon);
    }

    let body = crate::server::read_body(response, GAME_DETECTION_MAX_BODY_BYTES).await?;
    let path = path.to_path_buf();
    let meta_path = meta_path.to_path_buf();
    off_worker(move || {
        let json_bytes = if is_gzip {
            decode_gzip_bounded(&body, GAME_DETECTION_MAX_BODY_BYTES)?
        } else {
            body
        };
        GameDetectionCatalog::parse_bytes(&json_bytes).map_err(|error| error.to_string())?;
        write_bytes_atomic(&path, &json_bytes).map_err(|error| error.to_string())?;
        let meta = GameDetectionCacheMeta {
            origin: origin_key,
            etag: (!no_store).then_some(etag).flatten(),
            // A server fallback response (e.g. Discord was unreachable) is saved so
            // built-in overrides work immediately, without locking the cache fresh.
            fetched_at_unix_seconds: if no_store { 0 } else { now_seconds },
        };
        write_json_atomic(&meta_path, &meta).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())??;

    Ok(if no_store {
        DetectionRefreshOutcome::RetrySoon
    } else {
        DetectionRefreshOutcome::Fresh
    })
}

fn decode_gzip_bounded(bytes: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut decoder = flate2::read::GzDecoder::new(bytes).take(limit as u64 + 1);
    let mut decoded = Vec::new();
    decoder
        .read_to_end(&mut decoded)
        .map_err(|error| format!("failed to decompress gzip game detection catalog: {error}"))?;
    if decoded.len() > limit {
        return Err("decompressed game detection catalog is too large".into());
    }
    Ok(decoded)
}

fn read_detection_cache_meta(path: &Path) -> Option<GameDetectionCacheMeta> {
    let contents = fs::read_to_string(path).ok()?;
    serde_json::from_str(&contents).ok()
}

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Runs blocking file work on a thread of its own. The host's async tasks
/// read the agent's stdout and answer the app, so none of them may wait on a
/// disk.
async fn off_worker<T, F>(run: F) -> Result<T, RecorderHostError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|error| RecorderHostError::Process(format!("Blocking task failed: {error}")))
}

/// Writes `value` on a blocking thread. That write runs to completion even if
/// this future is dropped, so callers that hold a lock across it to order
/// writes and roll back memory must not be cancelled. Today they all run in
/// spawned tasks or command handlers that are never aborted.
async fn write_json_off_worker<T>(path: PathBuf, value: T) -> Result<(), RecorderHostError>
where
    T: Serialize + Send + 'static,
{
    off_worker(move || write_json_atomic(&path, &value)).await?
}

fn configure_runtime_environment(
    command: &mut Command,
    options: &RecorderHostOptions,
    detection_cache_path: Option<&Path>,
) {
    if let Some(path) = detection_cache_path {
        command.env(GAME_DETECTIONS_PATH_ENV, path);
    }
    let runtime = &options.obs_runtime_dir;
    command.env("ALLOY_OBS_RUNTIME_DIR", runtime);
    let candidates = [
        runtime.clone(),
        runtime.join("bin"),
        runtime.join("bin").join("64bit"),
    ];
    prepend_command_path(command, "PATH", &candidates);
    for candidate in [
        runtime.join("bin").join("64bit"),
        runtime.join("bin"),
        runtime.clone(),
    ] {
        if candidate.is_dir() {
            command.current_dir(candidate);
            break;
        }
    }
}

fn prepend_command_path(command: &mut Command, key: &str, paths: &[PathBuf]) {
    let present: Vec<PathBuf> = paths.iter().filter(|path| path.is_dir()).cloned().collect();
    if present.is_empty() {
        return;
    }
    let existing = env::var_os(key);
    let mut values = present;
    if let Some(existing) = existing {
        values.extend(env::split_paths(&existing));
    }
    if let Ok(joined) = env::join_paths(values) {
        command.env(key, joined);
    }
}

fn now_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}
