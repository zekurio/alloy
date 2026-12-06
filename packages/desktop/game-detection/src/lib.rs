//! Game detection catalog schema, path-suffix/argument/Steam AppId matcher, and
//! display-name helpers shared by the desktop host and recorder.

mod catalog;
mod display_name;
mod matcher;

pub use catalog::{
    CatalogError, CatalogWatcher, GAME_DETECTION_CATALOG_SCHEMA_VERSION, GAME_DETECTIONS_PATH_ENV,
    GameDetectionCatalog, GameDetectionEntry, GameDetectionRule, GameDetectionRuleOs,
};
pub use display_name::{
    ProcessDisplayName, clean_user_facing_process_name, readable_detected_game_name,
    user_facing_process_name,
};
pub use matcher::{
    CandidateGameMatch, Matcher, ProcessCandidate, has_argument, has_path_suffix,
    is_wine_system_path, normalize_path_lower, normalized_path, parse_steam_reaper_app_id,
    path_file_name, paths_equal,
};
