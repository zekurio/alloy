//! Saved servers, window geometry, and the theme, kept in `preferences.json`
//! in the data folder: the former Electron app's file, so an install keeps its
//! saved servers. Keys this module does not know stay in the file when it is
//! rewritten.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::theme::ThemePreferences;

const FILE: &str = "preferences.json";
const MAX_SAVED_SERVERS: usize = 8;
pub const MIN_WINDOW_WIDTH: f32 = 800.;
pub const MIN_WINDOW_HEIGHT: f32 = 600.;
const MAX_WINDOW_DIMENSION: f32 = 16_384.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedServer {
    pub server_url: String,
    pub server_version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowState {
    fn clamped(self) -> Self {
        Self {
            width: self
                .width
                .clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIMENSION)
                .round(),
            height: self
                .height
                .clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIMENSION)
                .round(),
            maximized: self.maximized,
        }
    }
}

pub struct Preferences {
    path: PathBuf,
}

impl Preferences {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE),
        }
    }

    /// Most recent first.
    pub fn servers(&self) -> Vec<SavedServer> {
        self.read()
            .get("servers")
            .and_then(|servers| serde_json::from_value::<Vec<SavedServer>>(servers.clone()).ok())
            .unwrap_or_default()
    }

    pub fn current_server(&self) -> Option<String> {
        self.servers()
            .into_iter()
            .next()
            .map(|server| server.server_url)
    }

    pub fn remember_server(&self, server_url: &str, version: &str) -> Vec<SavedServer> {
        let mut servers = self.servers();
        servers.retain(|saved| saved.server_url != server_url);
        servers.insert(
            0,
            SavedServer {
                server_url: server_url.to_owned(),
                server_version: version.to_owned(),
            },
        );
        servers.truncate(MAX_SAVED_SERVERS);
        self.set(
            "servers",
            serde_json::to_value(&servers).unwrap_or_default(),
        );
        servers
    }

    pub fn forget_server(&self, server_url: &str) -> Vec<SavedServer> {
        let mut servers = self.servers();
        servers.retain(|saved| saved.server_url != server_url);
        self.set(
            "servers",
            serde_json::to_value(&servers).unwrap_or_default(),
        );
        servers
    }

    pub fn window_state(&self) -> Option<WindowState> {
        let state: WindowState = serde_json::from_value(self.read().get("window")?.clone()).ok()?;
        let fits = |value: f32, min: f32| {
            value.is_finite() && (min..=MAX_WINDOW_DIMENSION).contains(&value)
        };
        (fits(state.width, MIN_WINDOW_WIDTH) && fits(state.height, MIN_WINDOW_HEIGHT))
            .then_some(state)
    }

    pub fn remember_window_state(&self, state: WindowState) {
        let state = state.clamped();
        self.set("window", serde_json::to_value(state).unwrap_or_default());
    }

    pub fn theme(&self) -> ThemePreferences {
        self.read()
            .get("theme")
            .and_then(|theme| serde_json::from_value(theme.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_theme(&self, theme: &ThemePreferences) {
        self.set("theme", serde_json::to_value(theme).unwrap_or_default());
    }

    /// A value this app stores under `native.<key>`.
    pub fn value<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let document = self.read();
        let native = document.get("native")?.as_object()?;
        serde_json::from_value(native.get(key)?.clone()).ok()
    }

    pub fn set_value<T: Serialize>(&self, key: &str, value: &T) {
        let mut document = self.read();
        let native = document
            .entry("native")
            .or_insert_with(|| Value::Object(Map::new()));
        if !native.is_object() {
            *native = Value::Object(Map::new());
        }
        if let Some(native) = native.as_object_mut() {
            native.insert(
                key.to_owned(),
                serde_json::to_value(value).unwrap_or_default(),
            );
        }
        self.write(document);
    }

    fn read(&self) -> Map<String, Value> {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return Map::new();
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(document)) => document,
            _ => {
                // Keep the unreadable file for inspection, then start over.
                let backup = self.path.with_extension("json.bak");
                if let Err(error) = fs::rename(&self.path, &backup) {
                    log::warn!("Could not set aside the corrupt preferences file: {error}");
                }
                Map::new()
            }
        }
    }

    fn set(&self, key: &str, value: Value) {
        let mut document = self.read();
        document.insert(key.to_owned(), value);
        self.write(document);
    }

    /// Writes through a temporary file, so a crash never leaves half a file.
    fn write(&self, document: Map<String, Value>) {
        let result = (|| -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            let temporary = self
                .path
                .with_extension(format!("json.{}.tmp", std::process::id()));
            let mut file = fs::File::create(&temporary)?;
            file.write_all(serde_json::to_string_pretty(&Value::Object(document))?.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, &self.path)
        })();
        if let Err(error) = result {
            log::warn!("Could not save preferences: {error}");
        }
    }
}
