use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::matcher::Matcher;

/// Matches `GAME_DETECTION_CATALOG_SCHEMA_VERSION` in `@alloy/contracts`.
pub const GAME_DETECTION_CATALOG_SCHEMA_VERSION: u32 = 2;

/// Environment variable pointing the recorder at the cached catalog JSON.
pub const GAME_DETECTIONS_PATH_ENV: &str = "ALLOY_GAME_DETECTIONS_PATH";

const CACHE_CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GameDetectionRuleOs {
    Win32,
    Linux,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetectionRule {
    pub path: String,
    pub os: GameDetectionRuleOs,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exact_name: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_launcher: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetectionEntry {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steam_app_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<GameDetectionRule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetectionCatalog {
    pub schema_version: u32,
    pub generated_at: String,
    pub games: Vec<GameDetectionEntry>,
}

#[derive(Debug)]
pub enum CatalogError {
    Json(serde_json::Error),
    UnsupportedSchemaVersion(u32),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid game detection catalog JSON: {error}"),
            Self::UnsupportedSchemaVersion(version) => write!(
                formatter,
                "unsupported game detection catalog schema version {version} (expected {GAME_DETECTION_CATALOG_SCHEMA_VERSION})"
            ),
        }
    }
}

impl std::error::Error for CatalogError {}

impl GameDetectionCatalog {
    pub fn empty() -> Self {
        Self {
            schema_version: GAME_DETECTION_CATALOG_SCHEMA_VERSION,
            generated_at: String::new(),
            games: Vec::new(),
        }
    }

    pub fn parse_json(contents: &str) -> Result<Self, CatalogError> {
        let catalog: Self = serde_json::from_str(contents).map_err(CatalogError::Json)?;
        if catalog.schema_version != GAME_DETECTION_CATALOG_SCHEMA_VERSION {
            return Err(CatalogError::UnsupportedSchemaVersion(
                catalog.schema_version,
            ));
        }
        Ok(catalog)
    }

    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, CatalogError> {
        let catalog: Self = serde_json::from_slice(bytes).map_err(CatalogError::Json)?;
        if catalog.schema_version != GAME_DETECTION_CATALOG_SCHEMA_VERSION {
            return Err(CatalogError::UnsupportedSchemaVersion(
                catalog.schema_version,
            ));
        }
        Ok(catalog)
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Watches the catalog file named by `ALLOY_GAME_DETECTIONS_PATH` and rebuilds
/// the compiled [`Matcher`] whenever the file's mtime changes.
#[derive(Default)]
pub struct CatalogWatcher {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    last_checked: Option<Instant>,
    matcher: Matcher,
}

impl CatalogWatcher {
    pub fn matcher(&self) -> &Matcher {
        &self.matcher
    }

    /// Checks for an updated catalog file if the poll interval has elapsed.
    /// Returns an error message only when a changed file could not be read or parsed.
    pub fn refresh_from_env(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self
            .last_checked
            .is_some_and(|last| now.duration_since(last) < CACHE_CHECK_INTERVAL)
        {
            return Ok(());
        }
        self.last_checked = Some(now);

        let Some(path) = env::var_os(GAME_DETECTIONS_PATH_ENV).map(PathBuf::from) else {
            return Ok(());
        };
        self.refresh_from_path(&path)
    }

    pub fn refresh_from_path(&mut self, path: &Path) -> Result<(), String> {
        if self.path.as_deref() != Some(path) {
            self.path = Some(path.to_path_buf());
            self.modified = None;
        }

        let Ok(metadata) = fs::metadata(path) else {
            return Ok(());
        };
        let modified = metadata.modified().ok();
        if self.modified.is_some() && self.modified == modified {
            return Ok(());
        }

        // Record the mtime before parsing so a corrupt file logs once per
        // change instead of every 5 seconds.
        self.modified = modified;

        let contents = fs::read_to_string(path).map_err(|error| {
            format!(
                "failed to read game detection catalog {}: {error}",
                path.display()
            )
        })?;
        let catalog = GameDetectionCatalog::parse_json(&contents).map_err(|error| {
            format!(
                "failed to parse game detection catalog {}: {error}",
                path.display()
            )
        })?;

        self.matcher = Matcher::from_catalog(&catalog);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn corrupt_catalog_reports_error_once_per_mtime() {
        let dir = env::temp_dir().join(format!(
            "alloy-gd-catalog-test-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game-detections.json");
        fs::write(&path, "{not valid json").unwrap();

        let mut watcher = CatalogWatcher::default();
        assert!(watcher.refresh_from_path(&path).is_err());
        assert!(watcher.refresh_from_path(&path).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }
}
