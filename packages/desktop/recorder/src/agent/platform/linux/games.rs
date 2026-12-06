//! Game detection from `/proc`. Wayland tells clients nothing about other
//! applications' windows, so a running allowed game counts as the focused
//! one. Only the user's own processes are visible in enough detail to match.

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt,
};

use super::desktop_entries::desktop_application;
use crate::agent::{
    game_matching::{
        candidate_game_detection_match, is_wine_system_path, normalize_path_lower,
        parse_steam_reaper_app_id, path_file_name, readable_detected_game_name,
        user_facing_process_name, ProcessCandidate, ProcessDisplayName,
    },
    platform::{DetectedGame, GameDetection},
};
use crate::types::{RecordingGame, RecordingGameProcess, RecordingSettings};

/// Wine and Proton processes that run beside every Windows game.
const WINE_HELPERS: &[&str] = &[
    "conhost.exe",
    "crashpad_handler.exe",
    "explorer.exe",
    "plugplay.exe",
    "rpcss.exe",
    "rundll32.exe",
    "services.exe",
    "start.exe",
    "steam.exe",
    "svchost.exe",
    "tabtip.exe",
    "wineboot.exe",
    "winedevice.exe",
    "winemenubuilder.exe",
];

const WINE_LOADERS: &[&str] = &["wine", "wine64", "wine-preloader", "wine64-preloader"];

/// x86 emulators on arm64 whose argv holds the real executable.
const EMULATORS: &[&str] = &[
    "box64",
    "fexinterpreter",
    "fexloader",
    "qemu-x86_64",
    "qemu-x86_64-static",
];

/// Desktop and helper processes that hold a GPU device but are not games.
const DESKTOP_PROCESSES: &[&str] = &[
    "alloy",
    "alloy-agent",
    "alloy-desktop",
    "bwrap",
    "cosmic-comp",
    "gamescope",
    "gnome-shell",
    "Hyprland",
    "kded6",
    "krunner",
    "kwin_wayland",
    "kwin_x11",
    "mutter",
    "niri",
    "obs",
    "obs-ffmpeg-mux",
    "pipewire",
    "plasmashell",
    "pv-adverb",
    "reaper",
    "srt-bwrap",
    "steam",
    "steamwebhelper",
    "sway",
    "WebKitWebProcess",
    "wineserver",
    "wireplumber",
    "xdg-desktop-portal",
    "xdg-desktop-portal-gtk",
    "xdg-desktop-portal-hyprland",
    "xdg-desktop-portal-kde",
    "xdg-desktop-portal-wlr",
    "Xwayland",
];

/// Userspace GPU drivers: Mesa, the Vulkan loader, and NVIDIA's libraries.
const GPU_DRIVER_LIBRARIES: &[&str] = &[
    "libgallium",
    "libvulkan",
    "libGLX_",
    "libEGL_",
    "libnvidia-",
];

/// The obs-vkcapture layer's name buffer holds 47 bytes and a terminator.
const VKCAPTURE_NAME_MAX_BYTES: usize = 47;

struct Process {
    pid: u32,
    start_ticks: u64,
    path: Option<String>,
    executable: Option<String>,
    args: Option<String>,
    windows_binary: bool,
}

struct ProcSnapshot {
    processes: Vec<Process>,
    ppids: HashMap<u32, u32>,
    reaper_steam_apps: HashMap<u32, String>,
}

pub(in crate::agent) fn detect_game_activity(
    active_game: Option<&DetectedGame>,
    settings: &RecordingSettings,
) -> Option<GameDetection> {
    let snapshot = own_processes();
    let candidates: Vec<_> = snapshot
        .processes
        .into_iter()
        .filter_map(|process| {
            detected_game(
                process,
                &snapshot.ppids,
                &snapshot.reaper_steam_apps,
                settings,
            )
        })
        .collect();
    // Keep the active game while it runs so a second unrelated game does not
    // steal its buffer, unless a higher-scoring process for the *same* game
    // appears (for example, the real game binary launching after a SteamAppId
    // helper or launcher).
    let game = active_game
        .and_then(|active| {
            let sticky = candidates
                .iter()
                .find(|candidate| candidate.window_key == active.window_key)?;
            let upgraded = active.game.id.as_deref().and_then(|active_id| {
                candidates
                    .iter()
                    .filter(|candidate| {
                        candidate.game.id.as_deref() == Some(active_id)
                            && candidate.detection_score > sticky.detection_score
                    })
                    .max_by_key(|candidate| {
                        (candidate.detection_score, candidate.process_start_ticks)
                    })
            });
            Some(upgraded.unwrap_or(sticky).clone())
        })
        .or_else(|| {
            candidates
                .into_iter()
                .max_by_key(|game| (game.detection_score, game.process_start_ticks))
        })?;
    Some(GameDetection { game })
}

pub(in crate::agent) fn is_detected_game_alive(game: &DetectedGame) -> bool {
    stat_fields(game.game.process_id).is_some_and(|(_, ticks)| ticks == game.process_start_ticks)
}

/// The name the PipeWire application audio capture matches for a game: the
/// Windows executable for a Proton game, which Wine reports as the stream's
/// application name, and otherwise the running binary's file name, which
/// PipeWire and PulseAudio clients report from `/proc/self/exe`. For a
/// Nix-wrapped game that is `.name-wrapped`, not the executable shown.
pub(in crate::agent) fn audio_target(game: &DetectedGame) -> Option<String> {
    game.game
        .path
        .as_deref()
        .and_then(path_file_name)
        .or_else(|| game.game.executable.clone())
        .filter(|target| !target.is_empty())
}

fn is_ignored_process(process: &Process) -> bool {
    let blocked_executable = process.executable.as_deref().is_some_and(|executable| {
        DESKTOP_PROCESSES.contains(&executable) || is_wine_helper(executable)
    });
    let wine_system = process.windows_binary
        && process
            .path
            .as_deref()
            .is_some_and(|path| is_wine_system_path(&normalize_path_lower(path)));
    blocked_executable || wine_system
}

fn detected_game(
    process: Process,
    ppids: &HashMap<u32, u32>,
    reaper_steam_apps: &HashMap<u32, String>,
    settings: &RecordingSettings,
) -> Option<DetectedGame> {
    if is_ignored_process(&process) {
        return None;
    }

    // Try manual rules and executable path/arg rules first, then cheap Steam
    // AppId lookups (in-memory reaper ancestry before `/proc/<pid>/environ`),
    // and only read `/proc/<pid>/maps` (`uses_gpu`) once a process actually
    // matches a catalog rule.
    let mut steam_app_id: Option<String> = None;
    let candidate = match candidate_game_detection_match(
        ProcessCandidate {
            path: process.path.as_deref(),
            executable: process.executable.as_deref(),
            args: process.args.as_deref(),
            title: None,
            class_name: None,
            steam_app_id: None,
            windows_binary: process.windows_binary,
        },
        settings,
    ) {
        Some(matched) => matched,
        None => {
            steam_app_id = inherited_reaper_steam_app_id(process.pid, ppids, reaper_steam_apps)
                .or_else(|| env_steam_app_id(process.pid));
            let app_id = steam_app_id.as_deref()?;
            candidate_game_detection_match(
                ProcessCandidate {
                    path: process.path.as_deref(),
                    executable: process.executable.as_deref(),
                    args: process.args.as_deref(),
                    title: None,
                    class_name: None,
                    steam_app_id: Some(app_id),
                    windows_binary: process.windows_binary,
                },
                settings,
            )?
        }
    };

    // Windows only counts a catalog match once the process has a game-like
    // window. Without window information, it counts once the process
    // renders, as in the picker; a game the user allowed always counts.
    if !candidate.manual && !uses_gpu(process.pid) {
        return None;
    }
    let name = readable_detected_game_name(&candidate);
    let Process {
        pid,
        start_ticks,
        args,
        windows_binary,
        ..
    } = process;
    Some(DetectedGame {
        game: RecordingGame {
            id: candidate.id,
            name,
            process_id: pid,
            executable: process.executable,
            path: process.path,
            icon_url: candidate.icon_url,
            window_title: None,
            window_class: None,
        },
        obs_window: vkcapture_client_name(pid),
        window_key: format!("pid:{pid}:{start_ticks}"),
        process_start_ticks: start_ticks,
        capture_dimensions: None,
        hdr_enabled: false,
        detection_score: candidate.detection_score,
        detection_args: args,
        steam_app_id,
        windows_binary,
    })
}

/// Processes for the "add a game" picker. Without window information, a
/// process that renders on the GPU stands in for one with a window.
pub(in crate::agent) fn list_game_processes() -> Vec<RecordingGameProcess> {
    let mut seen = HashSet::new();
    let mut items: Vec<_> = own_processes()
        .processes
        .into_iter()
        .filter(|process| !is_ignored_process(process) && uses_gpu(process.pid))
        .filter_map(|process| {
            let path = process.path?;
            let key = path.to_lowercase();
            if !seen.insert(key.clone()) {
                return None;
            }
            let desktop = desktop_application(
                Some(process.pid),
                &[process.executable.as_deref().unwrap_or_default()],
            );
            let name = desktop
                .as_ref()
                .and_then(|desktop| desktop.name.clone())
                .or_else(|| {
                    user_facing_process_name(ProcessDisplayName {
                        path: Some(&path),
                        preferred: None,
                        title: None,
                        executable: process.executable.as_deref(),
                        fallback: process.executable.as_deref(),
                    })
                })
                .unwrap_or_else(|| format!("Process {}", process.pid));
            Some(RecordingGameProcess {
                id: key,
                name,
                process_id: process.pid,
                executable: process.executable,
                path: Some(path),
                window_title: None,
                icon_url: desktop.and_then(|desktop| desktop.icon_url),
            })
        })
        .collect();
    items.sort_by_key(|item| item.name.to_lowercase());
    items
}

fn own_processes() -> ProcSnapshot {
    let Ok(uid) = fs::metadata("/proc/self").map(|metadata| metadata.uid()) else {
        return ProcSnapshot {
            processes: Vec::new(),
            ppids: HashMap::new(),
            reaper_steam_apps: HashMap::new(),
        };
    };
    let Ok(entries) = fs::read_dir("/proc") else {
        return ProcSnapshot {
            processes: Vec::new(),
            ppids: HashMap::new(),
            reaper_steam_apps: HashMap::new(),
        };
    };

    let mut processes = Vec::new();
    let mut ppids = HashMap::new();
    let mut reaper_steam_apps = HashMap::new();

    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if entry.metadata().ok().map(|meta| meta.uid()) != Some(uid) {
            continue;
        }
        let Some((ppid, start_ticks)) = stat_fields(pid) else {
            continue;
        };
        ppids.insert(pid, ppid);

        let argv = read_argv(pid);
        if argv.is_empty() {
            // Kernel threads have no command line.
            continue;
        }

        let exe_path = read_exe_path(pid);
        let exe_name = exe_path
            .as_deref()
            .and_then(path_file_name)
            .map(unwrapped_executable);

        // Steam wraps every Linux and Proton launch through `reaper SteamLaunch AppId=... -- <cmd>`.
        // Record the AppId against reaper's pid so its rendering child inherits it even if the game
        // scrubs `SteamAppId` from its environment, while keeping the child's pid for capture.
        if exe_name.as_deref() == Some("reaper") {
            if let Some(app_id) = parse_steam_reaper_app_id(&argv) {
                reaper_steam_apps.insert(pid, app_id.to_string());
            }
            continue;
        }

        let Some((path, args, windows_binary)) =
            resolve_process_identity(pid, exe_path.as_deref(), exe_name.as_deref(), &argv)
        else {
            continue;
        };
        let executable = path_file_name(&path).map(unwrapped_executable);

        processes.push(Process {
            pid,
            start_ticks,
            path: Some(path),
            executable,
            args,
            windows_binary,
        });
    }

    ProcSnapshot {
        processes,
        ppids,
        reaper_steam_apps,
    }
}

fn resolve_process_identity(
    pid: u32,
    exe_path: Option<&str>,
    exe_name: Option<&str>,
    argv: &[String],
) -> Option<(String, Option<String>, bool)> {
    let mut wine = exe_name.is_some_and(is_wine_loader);
    let emulated = exe_name.is_some_and(is_emulator);

    if wine || emulated {
        // Wine usually replaces argv[0] with the Windows executable path, while
        // under an emulator argv starts with `box64 wine game.exe`.
        let mut index = usize::from(emulated);
        while index < argv.len()
            && path_file_name(&argv[index])
                .as_deref()
                .is_some_and(is_wine_loader)
        {
            wine = true;
            index += 1;
        }
        let target = argv.get(index)?;
        let path = if wine && !is_absolute_path(target) {
            resolve_relative_path(pid, target)
        } else {
            target.clone()
        };
        let windows_binary = wine || is_windows_executable(&path);
        return Some((path, join_args(&argv[index + 1..]), windows_binary));
    }

    // Some Wine/Proton setups leave argv[0] as the Windows .exe even when the
    // loader binary has a custom name.
    if is_windows_executable(&argv[0]) {
        let path = if is_absolute_path(&argv[0]) {
            argv[0].clone()
        } else {
            resolve_relative_path(pid, &argv[0])
        };
        return Some((path, join_args(&argv[1..]), true));
    }

    let path = exe_path?.to_string();
    Some((path, join_args(&argv[1..]), false))
}

fn inherited_reaper_steam_app_id(
    pid: u32,
    ppids: &HashMap<u32, u32>,
    reaper_steam_apps: &HashMap<u32, String>,
) -> Option<String> {
    if reaper_steam_apps.is_empty() {
        return None;
    }
    let mut current = *ppids.get(&pid)?;
    for _ in 0..16 {
        if current == 0 {
            break;
        }
        if let Some(app_id) = reaper_steam_apps.get(&current) {
            return Some(app_id.clone());
        }
        let next = *ppids.get(&current)?;
        if next == current {
            break;
        }
        current = next;
    }
    None
}

fn env_steam_app_id(pid: u32) -> Option<String> {
    let environment = fs::read(format!("/proc/{pid}/environ")).ok()?;
    let mut fallback_game_id = None;
    for entry in environment.split(|byte| *byte == 0) {
        if let Some(value) = entry.strip_prefix(b"SteamAppId=") {
            if let Some(id) = valid_steam_app_id(value) {
                return Some(id);
            }
        } else if fallback_game_id.is_none() {
            if let Some(value) = entry.strip_prefix(b"SteamGameId=") {
                fallback_game_id = valid_steam_app_id(value);
            }
        }
    }
    fallback_game_id
}

fn valid_steam_app_id(raw: &[u8]) -> Option<String> {
    let value = std::str::from_utf8(raw).ok()?.trim();
    if value.is_empty() || value == "0" || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.to_string())
}

/// Returns `(ppid, start_ticks)` from `/proc/<pid>/stat`.
fn stat_fields(pid: u32) -> Option<(u32, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Field 2 is parenthesized and may contain spaces; fields after `)` start
    // at field 3 (state), field 4 is ppid (index 1), field 22 is starttime (index 19).
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    let ppid = fields.nth(1)?.parse::<u32>().ok()?;
    let start_ticks = fields.nth(17)?.parse::<u64>().ok()?;
    Some((ppid, start_ticks))
}

fn read_exe_path(pid: u32) -> Option<String> {
    let path = fs::read_link(format!("/proc/{pid}/exe"))
        .ok()?
        .to_string_lossy()
        .into_owned();
    Some(path.strip_suffix(" (deleted)").unwrap_or(&path).to_string())
}

fn read_argv(pid: u32) -> Vec<String> {
    let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return Vec::new();
    };
    // Wine pads cmdline with NULs after moving argv around; skip empty items.
    cmdline
        .split(|byte| *byte == 0)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

fn resolve_relative_path(pid: u32, path: &str) -> String {
    let Ok(cwd) = fs::read_link(format!("/proc/{pid}/cwd")) else {
        return path.to_string();
    };
    let cwd = cwd.to_string_lossy();
    let cwd = cwd.trim_end_matches('/');
    format!("{cwd}/{path}")
}

fn join_args(args: &[String]) -> Option<String> {
    if args.is_empty() {
        None
    } else {
        Some(args.join(" "))
    }
}

fn is_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

/// The name obs-vkcapture's layer reports for a process, which its capture
/// source compares exactly: `OBS_VKCAPTURE_NAME` when the game sets it, the
/// Wine program's `comm` (its executable, cut to 15 bytes) under the Wine
/// preloader, and the executable's file name otherwise.
fn vkcapture_client_name(pid: u32) -> Option<String> {
    if let Some(name) = environment_value(pid, "OBS_VKCAPTURE_NAME") {
        return Some(truncated(name, VKCAPTURE_NAME_MAX_BYTES));
    }
    let executable = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let name = executable.file_name()?.to_string_lossy().into_owned();
    let name = if name == "wine-preloader" || name == "wine64-preloader" {
        fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()?
            .trim_end_matches('\n')
            .to_string()
    } else {
        name
    };
    Some(truncated(name, VKCAPTURE_NAME_MAX_BYTES))
}

fn environment_value(pid: u32, name: &str) -> Option<String> {
    let environment = fs::read(format!("/proc/{pid}/environ")).ok()?;
    let prefix = format!("{name}=");
    environment
        .split(|byte| *byte == 0)
        .find_map(|entry| entry.strip_prefix(prefix.as_bytes()))
        .map(|value| String::from_utf8_lossy(value).into_owned())
}

fn truncated(mut value: String, max_bytes: usize) -> String {
    if value.len() > max_bytes {
        let mut end = max_bytes;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        value.truncate(end);
    }
    value
}

/// Nix wraps programs as `.name-wrapped` behind a `name` script.
pub(super) fn unwrapped_executable(executable: String) -> String {
    executable
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix("-wrapped"))
        .map(str::to_string)
        .unwrap_or(executable)
}

fn is_windows_executable(value: &str) -> bool {
    value.to_ascii_lowercase().ends_with(".exe")
}

fn is_wine_helper(executable: &str) -> bool {
    WINE_HELPERS.contains(&executable.to_ascii_lowercase().as_str())
}

fn is_wine_loader(executable: &str) -> bool {
    WINE_LOADERS.contains(&executable.to_ascii_lowercase().as_str())
}

fn is_emulator(executable: &str) -> bool {
    EMULATORS.contains(&executable.to_ascii_lowercase().as_str())
}

/// A process that loaded a userspace GPU driver renders. An open device file
/// is not enough: children inherit it from the process that started them.
fn uses_gpu(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/maps")).is_ok_and(|maps| {
        maps.lines()
            .filter_map(|line| line.rsplit_once('/').map(|(_, library)| library))
            .any(|library| {
                GPU_DRIVER_LIBRARIES
                    .iter()
                    .any(|prefix| library.starts_with(prefix))
            })
    })
}
