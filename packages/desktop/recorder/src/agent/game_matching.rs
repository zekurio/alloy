//! Recorder glue around `alloy-game-detection`: caches the compiled catalog
//! watched from `ALLOY_GAME_DETECTIONS_PATH` and adapts Windows product-name
//! lookups for process display names.

use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
pub(in crate::agent) use alloy_game_detection::{clean_user_facing_process_name, normalized_path};
#[cfg(target_os = "linux")]
pub(in crate::agent) use alloy_game_detection::{
    is_wine_system_path, normalize_path_lower, parse_steam_reaper_app_id,
};
pub(in crate::agent) use alloy_game_detection::{
    path_file_name, readable_detected_game_name, CandidateGameMatch, ProcessCandidate,
};

use alloy_game_detection::{CatalogWatcher, ProcessDisplayName as CoreDisplayName};

#[cfg(windows)]
use crate::agent::platform::application_display_name;
use crate::{protocol::SIDE_CAR_NAME, types::RecordingSettings};

#[derive(Clone, Copy)]
pub(in crate::agent) struct ProcessDisplayName<'a> {
    /// Windows reads the product name from the executable's version info.
    #[cfg_attr(not(windows), expect(dead_code))]
    pub(in crate::agent) path: Option<&'a str>,
    pub(in crate::agent) preferred: Option<&'a str>,
    pub(in crate::agent) title: Option<&'a str>,
    pub(in crate::agent) executable: Option<&'a str>,
    pub(in crate::agent) fallback: Option<&'a str>,
}

static CATALOG_WATCHER: OnceLock<Mutex<CatalogWatcher>> = OnceLock::new();

fn catalog_watcher() -> &'static Mutex<CatalogWatcher> {
    CATALOG_WATCHER.get_or_init(|| Mutex::new(CatalogWatcher::default()))
}

pub(in crate::agent) fn candidate_game_detection_match(
    candidate: ProcessCandidate<'_>,
    settings: &RecordingSettings,
) -> Option<CandidateGameMatch> {
    let mut watcher = catalog_watcher()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Err(error) = watcher.refresh_from_env() {
        eprintln!("[{SIDE_CAR_NAME}] {error}");
    }
    watcher.matcher().match_candidate(candidate, settings)
}

pub(in crate::agent) fn user_facing_process_name(input: ProcessDisplayName<'_>) -> Option<String> {
    #[cfg(windows)]
    let product_name = input.path.and_then(application_display_name);
    #[cfg(not(windows))]
    let product_name: Option<String> = None;

    alloy_game_detection::user_facing_process_name(CoreDisplayName {
        product_name: product_name.as_deref(),
        preferred: input.preferred,
        title: input.title,
        executable: input.executable,
        fallback: input.fallback,
    })
}
