//! The capture runtime (recorder sidecar, capture library, downloads) from
//! the `alloy-desktop` host crate, run in-process. Its events land in the
//! [`Desktop`] global, which views observe.

use std::sync::Arc;

use alloy_desktop::runtime::{CaptureAction, DesktopRuntime, RuntimeOptions, ShortcutDescriptions};
use anyhow::{Result, anyhow};
use gpui_kit::*;
use serde_json::Value;
use url::Url;

use crate::i18n::t;
use crate::paths::{APP_IDENTIFIER, AppPaths};
use crate::runtime;

#[derive(Default)]
pub struct Desktop {
    runtime: Option<Arc<DesktopRuntime>>,
    /// Why the runtime is unavailable, when it failed to start.
    pub error: Option<String>,
    /// The latest `recording.getStatus`, kept current from status events.
    pub status: Option<Value>,
    pub settings: Option<Value>,
    pub shortcuts: Option<Value>,
    /// The latest `audio-levels` samples, while the audio settings ask for them.
    pub audio_levels: Option<Value>,
    /// Bumped whenever the capture library changes.
    pub library_revision: u64,
    /// Bumped on every event, for views that redraw on any change.
    pub revision: u64,
    /// The last error the runtime reported, for a toast.
    pub last_error: Option<String>,
    selected: Option<Url>,
    /// `--action` requests that arrived before the runtime started.
    pending_actions: Vec<CaptureAction>,
}

impl Global for Desktop {}

impl Desktop {
    pub fn runtime(cx: &App) -> Option<Arc<DesktopRuntime>> {
        cx.try_global::<Desktop>()
            .and_then(|desktop| desktop.runtime.clone())
    }

    /// Opens the runtime in the background. Until it is open, desktop
    /// features show as unavailable. The recorder then starts and the
    /// shortcuts bind on their own, so a slow OBS start or a portal dialog
    /// waiting on the user holds up neither the library nor the settings,
    /// which follow both through events.
    pub fn init(paths: &AppPaths, cx: &mut App) {
        cx.set_global(Desktop::default());
        let (sender, receiver) = futures::channel::mpsc::unbounded::<Value>();
        let options = RuntimeOptions {
            data_dir: paths.data.clone(),
            cache_dir: paths.cache.clone(),
            replay_scratch_dir: paths.replay_scratch.clone(),
            default_output_dir: paths.default_output.clone(),
            native_root: paths.native_root.clone(),
        };
        let sink: Arc<dyn Fn(Value) + Send + Sync> = Arc::new(move |event| {
            let _ = sender.unbounded_send(event);
        });
        let descriptions = ShortcutDescriptions {
            clip: t("Save a clip").to_string(),
            screenshot: t("Take a screenshot").to_string(),
        };
        let open = runtime::io(async move {
            let runtime = DesktopRuntime::new(options, sink)
                .await
                .map_err(|error| anyhow!(error))?;
            let (status, settings, shortcuts) = futures::join!(
                runtime.invoke("recording.getStatus", &[]),
                runtime.invoke("recording.getSettings", &[]),
                runtime.invoke("recording.getShortcuts", &[]),
            );
            let starting = runtime.clone();
            runtime::detach(async move {
                futures::join!(
                    starting.start(),
                    starting.start_shortcuts(APP_IDENTIFIER.to_owned(), descriptions),
                );
            });
            Ok((runtime, status.ok(), settings.ok(), shortcuts.ok()))
        });
        cx.spawn(async move |cx| {
            let result = open.await;
            cx.update(|cx| {
                let desktop = cx.global_mut::<Desktop>();
                match result {
                    Ok((runtime, status, settings, shortcuts)) => {
                        if let Some(origin) = desktop.selected.clone() {
                            let runtime = runtime.clone();
                            runtime::detach(async move {
                                let _ = runtime.select_server(Some(origin)).await;
                            });
                        }
                        // `trigger` spawns on tokio, which this thread is not.
                        let _tokio = runtime::handle().enter();
                        for action in desktop.pending_actions.drain(..) {
                            runtime.trigger(action);
                        }
                        desktop.runtime = Some(runtime);
                        // Events that arrived first are newer.
                        desktop.status = desktop.status.take().or(status);
                        desktop.settings = desktop.settings.take().or(settings);
                        desktop.shortcuts = desktop.shortcuts.take().or(shortcuts);
                    }
                    Err(error) => {
                        log::warn!("The capture runtime did not start: {error:#}");
                        if !desktop.pending_actions.is_empty() {
                            log::warn!("Dropped the capture requested before it failed.");
                            desktop.pending_actions.clear();
                        }
                        desktop.error = Some(error.to_string());
                    }
                }
                desktop.revision += 1;
                cx.refresh_windows();
            });
        })
        .detach();
        cx.spawn(async move |cx| {
            use futures::StreamExt;
            let mut receiver = receiver;
            while let Some(event) = receiver.next().await {
                cx.update(|cx| Desktop::apply_event(event, cx));
            }
        })
        .detach();
    }

    fn apply_event(event: Value, cx: &mut App) {
        let desktop = cx.global_mut::<Desktop>();
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        // Status, replay-buffer, capture, and error events all carry the
        // status, as the web app reads it from any event.
        if let Some(status) = event.get("status") {
            desktop.status = Some(status.clone());
        }
        match kind.as_str() {
            "settings" => {
                desktop.settings = event.get("settings").cloned();
                // A new capture folder is another library, so it is read
                // again, as the web app does on every settings event.
                desktop.library_revision += 1;
            }
            "shortcuts" => desktop.shortcuts = event.get("state").cloned(),
            "audio-levels" => desktop.audio_levels = event.get("levels").cloned(),
            "error" => {
                desktop.last_error = event
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }
            kind if kind.starts_with("library")
                || kind.contains("capture")
                || kind.contains("download") =>
            {
                desktop.library_revision += 1;
            }
            _ => {}
        }
        desktop.revision += 1;
        cx.refresh_windows();
    }

    pub fn select_server(origin: Option<Url>, cx: &mut App) {
        let desktop = cx.default_global::<Desktop>();
        // A window reopened from the tray selects the same server again.
        if desktop.selected == origin {
            return;
        }
        desktop.selected = origin.clone();
        if let Some(runtime) = desktop.runtime.clone() {
            runtime::detach(async move {
                if let Err(error) = runtime.select_server(origin).await {
                    log::warn!("Could not select the server for the capture library: {error}");
                }
            });
        }
    }

    /// Runs a `recording.*` bridge operation.
    pub fn invoke(
        operation: &'static str,
        args: Vec<Value>,
        cx: &App,
    ) -> impl Future<Output = Result<Value>> + use<> {
        let runtime = Desktop::runtime(cx);
        runtime::io(async move {
            let runtime = runtime.ok_or_else(|| anyhow!("The desktop recorder is not running."))?;
            runtime
                .invoke(operation, &args)
                .await
                .map_err(|error| anyhow!(error))
        })
    }

    /// Saves a capture now, or once the runtime has opened. A runtime that
    /// failed to open saves nothing.
    pub fn trigger(action: CaptureAction, cx: &mut App) {
        let desktop = cx.default_global::<Desktop>();
        match &desktop.runtime {
            Some(runtime) => {
                // `trigger` spawns on tokio, which this thread is not.
                let _tokio = runtime::handle().enter();
                runtime.trigger(action);
            }
            None if desktop.error.is_some() => {
                log::warn!("Nothing was saved: the capture runtime did not start.");
            }
            None => desktop.pending_actions.push(action),
        }
    }

    /// Stops the recorder and the library server before the app exits.
    pub fn shutdown(cx: &App) -> impl Future<Output = ()> + use<> {
        let runtime = Desktop::runtime(cx);
        async move {
            if let Some(runtime) = runtime {
                let result =
                    runtime::io(
                        async move { runtime.shutdown().await.map_err(|error| anyhow!(error)) },
                    )
                    .await;
                if let Err(error) = result {
                    log::warn!("The capture runtime did not shut down cleanly: {error:#}");
                }
            }
        }
    }
}
