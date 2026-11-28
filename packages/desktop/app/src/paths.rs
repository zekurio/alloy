//! Where the app keeps its files. Matches the Electron shell's folders
//! (`src/main/paths.ts`), so an install keeps its settings, saved servers,
//! and capture library when it moves to this app.

use std::path::PathBuf;

/// The app identifier the data folders are named after.
pub const APP_IDENTIFIER: &str = "dev.zekurio.alloy";

#[derive(Clone, Debug)]
pub struct AppPaths {
    /// Settings, saved servers, the capture manifest, notification sounds.
    pub data: PathBuf,
    /// Regenerable data: thumbnails, export renders, recorder scratch.
    pub cache: PathBuf,
    pub logs: PathBuf,
    pub replay_scratch: PathBuf,
    pub default_output: PathBuf,
    /// The packaged `agent/`, `obs-runtime/`, and `ffmpeg/` folders.
    pub native_root: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let home = dirs::home_dir().unwrap_or_else(std::env::temp_dir);
        let default_output = dirs::video_dir()
            .unwrap_or_else(|| home.join("Videos"))
            .join("Alloy");
        let native_root = native_root();
        if cfg!(windows) {
            let roaming =
                dirs::config_dir().unwrap_or_else(|| home.join("AppData").join("Roaming"));
            let local = dirs::data_local_dir()
                .unwrap_or_else(|| home.join("AppData").join("Local"))
                .join(APP_IDENTIFIER);
            return Self {
                data: roaming.join(APP_IDENTIFIER),
                logs: local.join("logs"),
                cache: local,
                replay_scratch: std::env::temp_dir().join("Alloy").join("replay"),
                default_output,
                native_root,
            };
        }
        // XDG locations. The replay buffer stays out of `/tmp`, which is
        // often in memory.
        let data = dirs::data_dir()
            .unwrap_or_else(|| home.join(".local").join("share"))
            .join(APP_IDENTIFIER);
        let cache = dirs::cache_dir()
            .unwrap_or_else(|| home.join(".cache"))
            .join(APP_IDENTIFIER);
        Self {
            logs: data.join("logs"),
            replay_scratch: cache.join("replay"),
            data,
            cache,
            default_output,
            native_root,
        }
    }
}

/// The folder holding the recorder and its runtimes: `ALLOY_NATIVE_ROOT`
/// when set, else `resources/` next to the executable (installed builds), else
/// the Electron package's staged `resources/` (development builds).
fn native_root() -> PathBuf {
    if let Some(root) = std::env::var_os("ALLOY_NATIVE_ROOT") {
        return PathBuf::from(root);
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("resources")));
    if let Some(dir) = beside_exe.filter(|dir| dir.is_dir()) {
        return dir;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources")
}
