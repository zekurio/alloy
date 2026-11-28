//! Desktop updates (`updater.ts`): release checks against the latest GitHub
//! release's `latest.yml`, the installer download, its minisign signature
//! check, and the restart into the installer. The pill in the rail and the
//! row in Settings › Desktop › App (`ui`) drive it.
//!
//! As in Electron, only Windows release builds with a release key update
//! themselves; elsewhere the UI says updates are unavailable in this build.

#[cfg(debug_assertions)]
mod dev;
mod feed;
mod ui;

use std::path::{Path, PathBuf};
use std::time::Duration;

use alloy_desktop::update_signature::{ExpectedUpdate, UpdateSignatureError, verify_file};
use gpui_kit::*;

use self::feed::Release;
pub use self::ui::update_pill;
use crate::app::AppState;
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::{runtime, windows};

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const UNSUPPORTED: &str = "Automatic updates are unavailable in this build.";
const CHECK_FAILED: &str = "Couldn't check for updates.";
const DOWNLOAD_FAILED: &str = "Couldn't download the update.";
const RESTART_FAILED: &str = "Couldn't restart to update.";
const UNVERIFIED: &str = "The update couldn't be verified. Reinstall Alloy from the releases page.";
/// How long after launch the first check waits, so restoring the server and
/// starting the recorder are not competing with it.
const CHECK_STARTUP_DELAY: Duration = Duration::from_secs(5 * 60);
/// Releases ship a few times a week at most.
const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Checking,
    Available,
    Downloading,
    Downloaded,
}

/// `DesktopUpdateState`, less the fields no view reads.
#[derive(Clone, Debug)]
pub struct UpdateState {
    /// False when this build cannot update itself.
    pub supported: bool,
    pub status: Status,
    /// The pending update's version once one is known.
    pub version: Option<String>,
    /// From 0 to 1 while downloading.
    pub download_progress: Option<f32>,
    /// The last download failed its signature check and was deleted
    /// (`error: "unverified"`); the user should reinstall.
    pub unverified: bool,
}

impl UpdateState {
    /// The downloaded share in whole percent while downloading.
    pub fn download_percent(&self) -> Option<u8> {
        if self.status != Status::Downloading {
            return None;
        }
        let progress = self.download_progress.filter(|p| p.is_finite())?;
        Some((progress.clamp(0., 1.) * 100.).round() as u8)
    }
}

struct Updates {
    state: UpdateState,
    /// The trusted release keys, when this build has them.
    keys: Option<String>,
    /// The release the last check found.
    pending: Option<Release>,
    /// The verified installer, once downloaded.
    downloaded: Option<PathBuf>,
    check_in_flight: bool,
    download_in_flight: bool,
    install_in_flight: bool,
}

impl Global for Updates {}

/// Release keys: base64 minisign public key files, separated by whitespace
/// or commas, compiled in from `ALLOY_UPDATER_PUBLIC_KEY`.
fn public_keys() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Some(keys) = dev::public_keys() {
        return Some(keys);
    }
    option_env!("ALLOY_UPDATER_PUBLIC_KEY")
        .map(str::trim)
        .filter(|keys| !keys.is_empty())
        .map(str::to_owned)
}

/// Windows release builds with a release key, like packaged Electron builds.
fn supported(keys: &Option<String>) -> bool {
    #[cfg(debug_assertions)]
    if keys.is_some() && dev::feed().is_some() {
        return true;
    }
    keys.is_some() && cfg!(all(windows, not(debug_assertions)))
}

/// Sets up the updater and, when supported, polls the release feed in the
/// background while the app runs.
pub fn init(cx: &mut App) {
    let keys = public_keys();
    let supported = supported(&keys);
    cx.set_global(Updates {
        state: UpdateState {
            supported,
            status: Status::Idle,
            version: None,
            download_progress: None,
            unverified: false,
        },
        keys,
        pending: None,
        downloaded: None,
        check_in_flight: false,
        download_in_flight: false,
        install_in_flight: false,
    });
    if !supported {
        return;
    }
    #[allow(unused_mut)]
    let mut delay = CHECK_STARTUP_DELAY;
    #[cfg(debug_assertions)]
    if dev::feed().is_some() {
        delay = Duration::from_secs(5);
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        loop {
            let check = cx.update(check);
            if let Err(error) = check.await {
                log::warn!("Background update check failed: {error}");
            }
            cx.background_executor().timer(CHECK_INTERVAL).await;
        }
    })
    .detach();
}

/// The updates row of Settings › Desktop › App, embedded by that panel.
pub fn settings_section(_window: &mut Window, _cx: &mut App) -> AnyElement {
    ui::settings_section()
}

pub fn state(cx: &App) -> UpdateState {
    cx.try_global::<Updates>()
        .map(|updates| updates.state.clone())
        .unwrap_or(UpdateState {
            supported: false,
            status: Status::Idle,
            version: None,
            download_progress: None,
            unverified: false,
        })
}

/// A restart into the installer is under way.
pub fn installing(cx: &App) -> bool {
    cx.try_global::<Updates>()
        .is_some_and(|updates| updates.install_in_flight)
}

fn updates(cx: &mut App) -> Result<&mut Updates, SharedString> {
    match cx.try_global::<Updates>() {
        Some(updates) if updates.state.supported => Ok(cx.global_mut::<Updates>()),
        _ => Err(t(UNSUPPORTED)),
    }
}

/// Views redraw from the global.
fn publish(cx: &mut App) {
    cx.refresh_windows();
}

/// Checks the release feed. A check runs from idle or available, so a later
/// release replaces a pending update not downloaded yet. While available,
/// the status stays put so the UI does not flicker on every poll.
pub fn check(cx: &mut App) -> Task<Result<UpdateState, SharedString>> {
    let updates = match updates(cx) {
        Ok(updates) => updates,
        Err(error) => return Task::ready(Err(error)),
    };
    if updates.check_in_flight || !matches!(updates.state.status, Status::Idle | Status::Available)
    {
        return Task::ready(Ok(updates.state.clone()));
    }
    updates.check_in_flight = true;
    if updates.state.status == Status::Idle {
        updates.state.status = Status::Checking;
    }
    publish(cx);
    let lookup = runtime::io(async move {
        let client = feed::client()?;
        feed::latest(&client, CURRENT_VERSION).await
    });
    cx.spawn(async move |cx| {
        let result = lookup.await;
        cx.update(|cx| {
            let updates = cx.global_mut::<Updates>();
            updates.check_in_flight = false;
            let release = match result {
                Ok(release) => release,
                Err(error) => {
                    // A failed check leaves things where it started.
                    if updates.state.status == Status::Checking {
                        updates.state.status = Status::Idle;
                    }
                    log::warn!("{CHECK_FAILED} {error:#}");
                    publish(cx);
                    return Err(t(CHECK_FAILED));
                }
            };
            // A download that started during the check owns the update.
            let busy = updates.download_in_flight
                || matches!(
                    updates.state.status,
                    Status::Downloading | Status::Downloaded
                );
            if !busy {
                match release {
                    Some(release) => {
                        if updates.state.version.as_deref() != Some(release.version.as_str()) {
                            updates.downloaded = None;
                            // A different release may be signed properly.
                            updates.state.unverified = false;
                            updates.state.version = Some(release.version.clone());
                            updates.pending = Some(release);
                        }
                        updates.state.status = Status::Available;
                    }
                    None => {
                        updates.pending = None;
                        updates.downloaded = None;
                        updates.state.status = Status::Idle;
                        updates.state.version = None;
                        updates.state.unverified = false;
                    }
                }
            }
            let state = updates.state.clone();
            publish(cx);
            Ok(state)
        })
    })
}

enum DownloadFailure {
    Failed(anyhow::Error),
    Unverified(String),
}

/// The installer's folder. On Windows it is electron-updater's cache, which
/// the uninstaller removes.
fn download_dir(cx: &App) -> PathBuf {
    if cfg!(windows)
        && let Some(local) = dirs::data_local_dir()
    {
        return local.join("alloy-updater").join("pending");
    }
    AppState::get(cx)
        .paths
        .cache
        .join("updater")
        .join("pending")
}

/// Downloads the available update and checks its signature, which must
/// name the installer and its version, newer than the running app. An
/// installer that fails is deleted.
pub fn download(cx: &mut App) -> Task<Result<UpdateState, SharedString>> {
    let dir = download_dir(cx);
    let updates = match updates(cx) {
        Ok(updates) => updates,
        Err(error) => return Task::ready(Err(error)),
    };
    let (Some(release), Some(keys)) = (updates.pending.clone(), updates.keys.clone()) else {
        return Task::ready(Ok(updates.state.clone()));
    };
    if updates.download_in_flight || updates.downloaded.is_some() {
        return Task::ready(Ok(updates.state.clone()));
    }
    updates.download_in_flight = true;
    updates.state.status = Status::Downloading;
    updates.state.download_progress = Some(0.);
    updates.state.unverified = false;
    publish(cx);

    let (progress_sender, mut progress) = futures::channel::mpsc::unbounded::<f32>();
    let version = release.version.clone();
    let work = runtime::io(async move {
        Ok(fetch_and_verify(&release, &keys, &dir, move |fraction| {
            let _ = progress_sender.unbounded_send(fraction);
        })
        .await)
    });
    cx.spawn(async move |cx| {
        let progress_task = cx.spawn(async move |cx| {
            use futures::StreamExt;
            while let Some(fraction) = progress.next().await {
                cx.update(|cx| {
                    let updates = cx.global_mut::<Updates>();
                    if !updates.download_in_flight {
                        return;
                    }
                    // Whole percent steps, so the views redraw at most a
                    // hundred times per download.
                    let previous = updates.state.download_progress.unwrap_or(0.);
                    if (fraction * 100.).floor() > (previous * 100.).floor() {
                        updates.state.download_progress = Some(fraction);
                        publish(cx);
                    }
                });
            }
        });
        let result = work
            .await
            .unwrap_or_else(|error| Err(DownloadFailure::Failed(error)));
        drop(progress_task);
        cx.update(|cx| {
            let updates = cx.global_mut::<Updates>();
            updates.download_in_flight = false;
            updates.state.download_progress = None;
            let outcome = match result {
                Ok(path) => {
                    updates.downloaded = Some(path);
                    updates.state.status = Status::Downloaded;
                    updates.state.version = Some(version);
                    Ok(updates.state.clone())
                }
                Err(DownloadFailure::Unverified(reason)) => {
                    updates.state.status = Status::Available;
                    updates.state.unverified = true;
                    log::warn!("{UNVERIFIED} {reason}");
                    Err(t(UNVERIFIED))
                }
                Err(DownloadFailure::Failed(error)) => {
                    updates.state.status = Status::Available;
                    log::warn!("{DOWNLOAD_FAILED} {error:#}");
                    Err(t(DOWNLOAD_FAILED))
                }
            };
            publish(cx);
            outcome
        })
    })
}

async fn fetch_and_verify(
    release: &Release,
    keys: &str,
    dir: &Path,
    progress: impl Fn(f32),
) -> Result<PathBuf, DownloadFailure> {
    let failed = |error: anyhow::Error| DownloadFailure::Failed(error);
    // A fresh download each time; an older one may belong to another
    // release.
    let _ = tokio::fs::remove_dir_all(dir).await;
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|error| failed(error.into()))?;
    let path = dir.join(&release.file);
    let client = feed::client().map_err(failed)?;
    feed::download(&client, release, &path, progress)
        .await
        .map_err(failed)?;
    let Some(signature) = release.signature.clone() else {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(DownloadFailure::Unverified(
            "The release has no update signature.".to_owned(),
        ));
    };
    let (keys, checked, version) = (keys.to_owned(), path.clone(), release.version.clone());
    let verified = tokio::task::spawn_blocking(move || {
        verify_file(
            &keys,
            &signature,
            &checked,
            &ExpectedUpdate {
                version: &version,
                current_version: CURRENT_VERSION,
            },
        )
    })
    .await
    .map_err(|error| failed(error.into()))?;
    match verified {
        Ok(()) => Ok(path),
        Err(UpdateSignatureError::Unreadable) => Err(failed(anyhow::anyhow!(
            "Could not read the downloaded update."
        ))),
        Err(UpdateSignatureError::Invalid) => {
            if let Err(error) = tokio::fs::remove_file(&path).await {
                log::warn!("Couldn't delete the unverified update. {error}");
            }
            Err(DownloadFailure::Unverified(format!(
                "{} failed its signature check.",
                release.file
            )))
        }
    }
}

/// Stops the recorder, then starts the downloaded installer and quits; the
/// installer restarts Alloy once it has finished. When the installer does
/// not start, the recorder resumes.
pub fn restart_to_install(cx: &mut App) -> Task<Result<(), SharedString>> {
    let updates = match updates(cx) {
        Ok(updates) => updates,
        Err(error) => return Task::ready(Err(error)),
    };
    let Some(installer) = updates.downloaded.clone() else {
        return Task::ready(Ok(()));
    };
    if updates.install_in_flight {
        return Task::ready(Ok(()));
    }
    let Some(runtime) = Desktop::runtime(cx) else {
        return Task::ready(Err(t("The desktop recorder is not running.")));
    };
    cx.global_mut::<Updates>().install_in_flight = true;
    publish(cx);
    let origin = AppState::api(cx).map(|api| api.origin().clone());
    let stopping = runtime.clone();
    let stop = runtime::io(async move { stopping.shutdown().await.map_err(anyhow::Error::msg) });
    cx.spawn(async move |cx| {
        let failure = match stop.await {
            Err(error) => error.to_string(),
            Ok(()) => match launch_installer(&installer) {
                Ok(()) => {
                    log::info!("Starting the update installer {}", installer.display());
                    cx.update(windows::quit_stopped);
                    return Ok(());
                }
                Err(error) => {
                    log::warn!("{RESTART_FAILED} {error}");
                    t(RESTART_FAILED).to_string()
                }
            },
        };
        cx.update(|cx| {
            cx.global_mut::<Updates>().install_in_flight = false;
            publish(cx);
        });
        // The window stays open, so its server is selected again.
        let resumed = runtime::io(async move {
            runtime
                .resume_after_failed_update(origin)
                .await
                .map_err(anyhow::Error::msg)
        })
        .await;
        if let Err(error) = resumed {
            log::warn!("Could not resume Alloy after the failed update ({failure}): {error:#}");
            return Err(t("Could not resume Alloy after the failed update."));
        }
        Err(failure.into())
    })
}

/// NSIS, silently, as electron-updater runs it: `--updated` keeps the app
/// data the uninstall step would remove, and `--force-run` starts Alloy
/// again afterwards.
#[cfg(windows)]
fn launch_installer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    Command::new(path)
        .args(["--updated", "/S", "--force-run"])
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

#[cfg(not(windows))]
fn launch_installer(_path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Only the Windows installer can update Alloy.",
    ))
}
