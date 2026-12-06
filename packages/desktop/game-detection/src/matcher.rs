use std::collections::HashMap;

use alloy_protocol::types::{RecordingAllowedGame, RecordingSettings};

use crate::catalog::{GameDetectionCatalog, GameDetectionRuleOs};

/// Manual allow-list entries always outrank automatic catalog matches.
const MANUAL_ALLOW_SCORE: i32 = 1_000_000;
/// Base score for an executable path/argument rule match. More specific paths
/// and argument rules add to this score so the tightest match wins.
const RULE_MATCH_BASE_SCORE: i32 = 100_000;
const ARGUMENT_MATCH_BONUS: i32 = 50_000;
/// Score when full path is unavailable (e.g. anti-cheat denied OpenProcess)
/// and the bare executable basename uniquely maps to one game.
const BASENAME_FALLBACK_SCORE: i32 = 90_000;
/// Steam AppId match score. Lower than a direct executable rule so a Steam
/// game's actual binary outranks any GPU-accelerated helper sharing the AppId.
const STEAM_APP_ID_SCORE: i32 = 50_000;

/// Window classes that belong to desktop shells, splash screens, overlays, or
/// launchers rather than the game's capture window.
const WINDOW_CLASS_DENY_TERMS: &[&str] = &[
    "plasmashell",
    "splashscreen",
    "splashwindow",
    "splashclass",
    "launcher",
    "cheat",
    "console",
    "amddvroverlaywindowclass",
];

/// Executable basenames containing these terms are rejected even when Discord
/// did not flag them with `is_launcher: true` (e.g. `skyrimlauncher.exe`).
/// Kept on the basename rather than args so modded Minecraft under
/// `org.prismlauncher.EntryPoint` still matches `java`, and `cheat`/`console`
/// stay class-only so games such as Screencheat match.
const EXECUTABLE_DENY_TERMS: &[&str] = &[
    "splashscreen",
    "splashwindow",
    "splashclass",
    "amddvroverlaywindowclass",
    "launcher",
];

/// Splash and overlay terms rejected in window titles.
const TITLE_DENY_TERMS: &[&str] = &[
    "splashscreen",
    "splashwindow",
    "splashclass",
    "amddvroverlaywindowclass",
];

/// Shared runtimes that must never match via the access-denied basename-only
/// fallback.
const SHARED_BASENAME_RUNTIMES: &[&str] = &[
    "cmd.exe",
    "dotnet",
    "dotnet.exe",
    "electron",
    "electron.exe",
    "explorer.exe",
    "godot",
    "godot.exe",
    "java",
    "java.exe",
    "javaw.exe",
    "love",
    "love.exe",
    "mono",
    "mono.exe",
    "node",
    "node.exe",
    "powershell.exe",
    "pwsh.exe",
    "python",
    "python.exe",
    "python3",
    "python3.exe",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessCandidate<'a> {
    pub path: Option<&'a str>,
    pub executable: Option<&'a str>,
    pub args: Option<&'a str>,
    pub title: Option<&'a str>,
    pub class_name: Option<&'a str>,
    pub steam_app_id: Option<&'a str>,
    /// True for Windows processes and Linux Wine/Proton processes.
    pub windows_binary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateGameMatch {
    pub id: Option<String>,
    /// True when the user explicitly allowed this process rather than the
    /// catalog matching it.
    pub manual: bool,
    pub name: String,
    pub icon_url: Option<String>,
    pub detection_score: i32,
}

#[derive(Clone, Debug)]
struct IndexedGame {
    id: String,
    name: String,
    icon_url: Option<String>,
}

#[derive(Clone, Debug)]
struct IndexedRule {
    /// Lowercase forward-slash path suffix, or bare basename if `exact_name`.
    path: String,
    /// True for Discord's `>` rules, which match only on basename.
    exact_name: bool,
    args: Option<String>,
    is_launcher: bool,
    game_index: usize,
}

enum ExecutableMatch {
    Game(CandidateGameMatch),
    SuppressedLauncher,
    None,
}

/// Compiled lookup tables for fast per-tick process matching.
#[derive(Clone, Debug, Default)]
pub struct Matcher {
    games: Vec<IndexedGame>,
    windows_rules: HashMap<String, Vec<IndexedRule>>,
    linux_rules: HashMap<String, Vec<IndexedRule>>,
    steam_apps: HashMap<String, usize>,
}

impl Matcher {
    pub fn from_catalog(catalog: &GameDetectionCatalog) -> Self {
        let mut games = Vec::with_capacity(catalog.games.len());
        let mut windows_rules: HashMap<String, Vec<IndexedRule>> = HashMap::new();
        let mut linux_rules: HashMap<String, Vec<IndexedRule>> = HashMap::new();
        let mut steam_apps: HashMap<String, usize> = HashMap::new();

        for entry in &catalog.games {
            let id = entry.id.trim();
            let name = entry.name.trim();
            if id.is_empty() || name.is_empty() {
                continue;
            }

            let game_index = games.len();
            games.push(IndexedGame {
                id: id.to_string(),
                name: name.to_string(),
                icon_url: discord_icon_url(id, entry.icon_hash.as_deref()),
            });

            for app_id in &entry.steam_app_ids {
                let app_id = app_id.trim();
                if !app_id.is_empty() {
                    steam_apps.entry(app_id.to_string()).or_insert(game_index);
                }
            }

            for rule in &entry.rules {
                let path = normalize_rule_path(&rule.path);
                if path.is_empty() {
                    continue;
                }
                let Some(basename) = base_name(&path) else {
                    continue;
                };
                let args = rule
                    .args
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
                let bucket = match rule.os {
                    GameDetectionRuleOs::Win32 => &mut windows_rules,
                    GameDetectionRuleOs::Linux => &mut linux_rules,
                };
                bucket
                    .entry(basename.to_string())
                    .or_default()
                    .push(IndexedRule {
                        path,
                        exact_name: rule.exact_name,
                        args,
                        is_launcher: rule.is_launcher,
                        game_index,
                    });
            }
        }

        Self {
            games,
            windows_rules,
            linux_rules,
            steam_apps,
        }
    }

    pub fn is_steam_app(&self, app_id: &str) -> bool {
        self.steam_apps.contains_key(app_id.trim())
    }

    pub fn match_candidate(
        &self,
        candidate: ProcessCandidate<'_>,
        settings: &RecordingSettings,
    ) -> Option<CandidateGameMatch> {
        // A denied game always wins over an allowed or catalog match.
        if manual_game_match(&settings.denied_games, candidate.path, candidate.executable).is_some()
        {
            return None;
        }

        if let Some(game) = manual_game_match(
            &settings.allowed_games,
            candidate.path,
            candidate.executable,
        ) {
            return Some(CandidateGameMatch {
                id: Some(game.id.clone()),
                manual: true,
                name: game.name.clone(),
                icon_url: game.icon_url.clone(),
                detection_score: MANUAL_ALLOW_SCORE,
            });
        }

        if has_blocked_identity(candidate.title, candidate.executable, candidate.class_name) {
            return None;
        }

        self.match_catalog_only(candidate)
    }

    pub fn match_catalog_only(
        &self,
        candidate: ProcessCandidate<'_>,
    ) -> Option<CandidateGameMatch> {
        match self.match_by_executable_rule(candidate) {
            ExecutableMatch::Game(matched) => return Some(matched),
            ExecutableMatch::SuppressedLauncher => return None,
            ExecutableMatch::None => {}
        }

        if let Some(app_id) = candidate.steam_app_id.map(str::trim)
            && let Some(&game_index) = self.steam_apps.get(app_id)
        {
            return Some(self.build_match(game_index, STEAM_APP_ID_SCORE));
        }

        None
    }

    fn match_by_executable_rule(&self, candidate: ProcessCandidate<'_>) -> ExecutableMatch {
        let rules = if candidate.windows_binary {
            &self.windows_rules
        } else {
            &self.linux_rules
        };

        if let Some(raw_path) = candidate.path {
            let full_path = normalize_path_lower(raw_path);
            let Some(basename) = base_name(&full_path) else {
                return ExecutableMatch::None;
            };
            let Some(bucket) = rules.get(basename) else {
                return ExecutableMatch::None;
            };

            let mut best: Option<(usize, i32)> = None;
            let mut matched_launcher = false;
            for rule in bucket {
                if !rule.exact_name && !has_path_suffix(&full_path, &rule.path) {
                    continue;
                }
                if let Some(wanted_args) = rule.args.as_deref() {
                    let Some(process_args) = candidate.args else {
                        continue;
                    };
                    if !has_argument(process_args, wanted_args) {
                        continue;
                    }
                }
                if rule.is_launcher {
                    matched_launcher = true;
                    continue;
                }
                let score = RULE_MATCH_BASE_SCORE
                    + i32::try_from(rule.path.len()).unwrap_or(10_000)
                    + if rule.args.is_some() {
                        ARGUMENT_MATCH_BONUS
                    } else {
                        0
                    };
                if best.is_none_or(|(_, best_score)| score > best_score) {
                    best = Some((rule.game_index, score));
                }
            }
            if let Some((game_index, score)) = best {
                return ExecutableMatch::Game(self.build_match(game_index, score));
            }
            return if matched_launcher {
                ExecutableMatch::SuppressedLauncher
            } else {
                ExecutableMatch::None
            };
        }

        // Full path is absent (for example, Windows anti-cheat denied
        // OpenProcess and we only have the executable basename from a process
        // snapshot). Match only when the basename is not a shared runtime and
        // every rule in its bucket points unambiguously to one non-launcher
        // game without requiring arguments.
        let Some(basename) = candidate
            .executable
            .map(normalize_path_lower)
            .and_then(|value| base_name(&value).map(str::to_string))
        else {
            return ExecutableMatch::None;
        };
        if SHARED_BASENAME_RUNTIMES.contains(&basename.as_str()) {
            return ExecutableMatch::None;
        }
        let Some(bucket) = rules.get(&basename) else {
            return ExecutableMatch::None;
        };
        let mut unique_game: Option<usize> = None;
        for rule in bucket {
            if rule.is_launcher || rule.args.is_some() {
                return ExecutableMatch::None;
            }
            match unique_game {
                None => unique_game = Some(rule.game_index),
                Some(existing) if existing == rule.game_index => {}
                Some(_) => return ExecutableMatch::None,
            }
        }
        match unique_game {
            Some(game_index) => {
                ExecutableMatch::Game(self.build_match(game_index, BASENAME_FALLBACK_SCORE))
            }
            None => ExecutableMatch::None,
        }
    }

    fn build_match(&self, game_index: usize, detection_score: i32) -> CandidateGameMatch {
        let game = &self.games[game_index];
        CandidateGameMatch {
            id: Some(game.id.clone()),
            manual: false,
            name: game.name.clone(),
            icon_url: game.icon_url.clone(),
            detection_score,
        }
    }
}

fn discord_icon_url(game_id: &str, icon_hash: Option<&str>) -> Option<String> {
    let hash = icon_hash?.trim();
    if hash.is_empty() {
        return None;
    }
    if hash.starts_with("https://") || hash.starts_with("http://") {
        return Some(hash.to_string());
    }
    Some(format!(
        "https://cdn.discordapp.com/app-icons/{game_id}/{hash}.png"
    ))
}

fn has_blocked_identity(
    title: Option<&str>,
    executable: Option<&str>,
    class_name: Option<&str>,
) -> bool {
    if class_name.is_some_and(|value| contains_any_folded(value, WINDOW_CLASS_DENY_TERMS)) {
        return true;
    }
    if executable
        .and_then(|value| base_name(&normalize_path_lower(value)).map(str::to_string))
        .is_some_and(|value| contains_any_folded(&value, EXECUTABLE_DENY_TERMS))
    {
        return true;
    }
    title.is_some_and(|value| contains_any_folded(value, TITLE_DENY_TERMS))
}

fn contains_any_folded(value: &str, terms: &[&str]) -> bool {
    let lower = value.to_ascii_lowercase();
    let compact = lower.replace(' ', "");
    terms
        .iter()
        .any(|term| lower.contains(term) || compact.contains(term))
}

/// Normalizes backslashes to forward slashes without changing case.
pub fn normalized_path(path: &str) -> String {
    path.replace('\\', "/")
}

/// Lowercases ASCII and normalizes backslashes to forward slashes.
pub fn normalize_path_lower(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn normalize_rule_path(path: &str) -> String {
    normalize_path_lower(path)
        .trim()
        .trim_matches('/')
        .to_string()
}

fn base_name(normalized_path: &str) -> Option<&str> {
    normalized_path
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
}

pub fn path_file_name(path: &str) -> Option<String> {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_string)
}

/// Returns true when `path` ends with `suffix` on a `/` directory boundary.
pub fn has_path_suffix(normalized_full_path: &str, normalized_suffix: &str) -> bool {
    if !normalized_full_path.ends_with(normalized_suffix) {
        return false;
    }
    normalized_full_path.len() == normalized_suffix.len()
        || normalized_full_path
            .as_bytes()
            .get(normalized_full_path.len() - normalized_suffix.len() - 1)
            == Some(&b'/')
}

/// Whole-word argument search so `-game hl2` does not match `-game hl2mp`.
pub fn has_argument(cmdline: &str, wanted: &str) -> bool {
    if wanted.is_empty() {
        return true;
    }
    let bytes = cmdline.as_bytes();
    let mut offset = 0;
    while let Some(relative) = cmdline[offset..].find(wanted) {
        let start = offset + relative;
        let end = start + wanted.len();
        let starts_word = start == 0 || bytes[start - 1].is_ascii_whitespace();
        let ends_word = end == bytes.len() || bytes[end].is_ascii_whitespace();
        if starts_word && ends_word {
            return true;
        }
        offset = start + 1;
    }
    false
}

/// Wine's own services (`c:/windows/system32/...`) and Proton's drive_c windows stubs.
pub fn is_wine_system_path(normalized_lower_path: &str) -> bool {
    normalized_lower_path.starts_with("c:/windows/")
        || normalized_lower_path.contains("/drive_c/windows/")
}

/// Extracts the Steam AppId from Steam's Linux `reaper` wrapper argv:
/// `reaper SteamLaunch AppId=400 -- ./game ...`
pub fn parse_steam_reaper_app_id(argv: &[String]) -> Option<&str> {
    if argv.len() < 3 || argv[1] != "SteamLaunch" {
        return None;
    }
    let mut app_id = None;
    for (index, arg) in argv.iter().enumerate().skip(2) {
        if arg == "--" {
            return (index + 1 < argv.len()).then_some(app_id).flatten();
        }
        if let Some(value) = arg.strip_prefix("AppId=")
            && !value.is_empty()
        {
            app_id = Some(value);
        }
    }
    None
}

/// Windows paths, including the ones Wine runs Proton games from, ignore
/// case; native Linux paths don't.
pub fn paths_equal(left: &str, right: &str) -> bool {
    let (left, right) = (normalized_path(left), normalized_path(right));
    let (left, right) = (left.trim_end_matches('/'), right.trim_end_matches('/'));
    if cfg!(windows) || windows_path(left) || windows_path(right) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

/// A normalized path with a drive letter, such as `C:/Games/game.exe`.
fn windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Matches a user's manual allow or deny entry. Absolute saved paths require
/// an exact path match; legacy relative saved paths (such as older Linux Wine
/// entries recorded from a relative `argv[0]`) match as a path suffix. When
/// the OS denied process-path inspection, falls back to executable basename.
fn manual_game_match<'a>(
    games: &'a [RecordingAllowedGame],
    path: Option<&str>,
    executable: Option<&str>,
) -> Option<&'a RecordingAllowedGame> {
    if let Some(path) = path {
        let lower_path = normalize_path_lower(path);
        return games.iter().rev().find(|game| {
            game.path.as_deref().is_some_and(|allowed| {
                let normalized_allowed = normalized_path(allowed);
                if normalized_allowed.starts_with('/') || windows_path(&normalized_allowed) {
                    paths_equal(allowed, path)
                } else {
                    let suffix = normalize_rule_path(allowed);
                    !suffix.is_empty() && has_path_suffix(&lower_path, &suffix)
                }
            })
        });
    }

    let executable = executable?.trim();
    if executable.is_empty() {
        return None;
    }
    games.iter().rev().find(|game| {
        game.executable
            .as_deref()
            .or_else(|| {
                game.path
                    .as_deref()
                    .and_then(|p| p.rsplit(['\\', '/']).next())
            })
            .is_some_and(|allowed| allowed.eq_ignore_ascii_case(executable))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{
        GAME_DETECTION_CATALOG_SCHEMA_VERSION, GameDetectionEntry, GameDetectionRule,
    };

    fn rule(
        path: &str,
        os: GameDetectionRuleOs,
        exact_name: bool,
        args: Option<&str>,
    ) -> GameDetectionRule {
        GameDetectionRule {
            path: path.into(),
            os,
            exact_name,
            args: args.map(str::to_string),
            is_launcher: false,
        }
    }

    fn sample_catalog() -> GameDetectionCatalog {
        GameDetectionCatalog {
            schema_version: GAME_DETECTION_CATALOG_SCHEMA_VERSION,
            generated_at: "2026-12-06T00:00:00Z".into(),
            games: vec![
                GameDetectionEntry {
                    id: "1544195652903247973".into(),
                    name: "Teamfight Tactics".into(),
                    icon_hash: Some("d3565d3ac6d570e99928b1a3f1c02d04".into()),
                    steam_app_ids: vec![],
                    rules: vec![
                        rule(
                            "win64/tftclient-win64-shipping.exe",
                            GameDetectionRuleOs::Win32,
                            false,
                            None,
                        ),
                        rule("tftclient.exe", GameDetectionRuleOs::Win32, true, None),
                    ],
                },
                GameDetectionEntry {
                    id: "1402418491272986635".into(),
                    name: "Minecraft".into(),
                    icon_hash: None,
                    steam_app_ids: vec![],
                    rules: vec![
                        rule(
                            "java",
                            GameDetectionRuleOs::Linux,
                            true,
                            Some("org.prismlauncher.EntryPoint"),
                        ),
                        rule(
                            "javaw.exe",
                            GameDetectionRuleOs::Win32,
                            true,
                            Some("net.minecraft.client.main.Main"),
                        ),
                        rule(
                            "minecraft/runtime/jre-x64/1.8.0_25/bin/javaw.exe",
                            GameDetectionRuleOs::Win32,
                            false,
                            None,
                        ),
                    ],
                },
                GameDetectionEntry {
                    id: "440-game".into(),
                    name: "Team Fortress 2".into(),
                    icon_hash: None,
                    steam_app_ids: vec!["440".into()],
                    rules: vec![rule(
                        "hl2.exe",
                        GameDetectionRuleOs::Win32,
                        true,
                        Some("-game tf"),
                    )],
                },
                GameDetectionEntry {
                    id: "4000-game".into(),
                    name: "Garry's Mod".into(),
                    icon_hash: None,
                    steam_app_ids: vec!["4000".into()],
                    rules: vec![rule(
                        "hl2.exe",
                        GameDetectionRuleOs::Win32,
                        true,
                        Some("-game garrysmod"),
                    )],
                },
                GameDetectionEntry {
                    id: "730-game".into(),
                    name: "Counter-Strike 2".into(),
                    icon_hash: None,
                    steam_app_ids: vec!["730".into()],
                    rules: vec![rule(
                        "win64/cs2.exe",
                        GameDetectionRuleOs::Win32,
                        false,
                        None,
                    )],
                },
                GameDetectionEntry {
                    id: "skyrim".into(),
                    name: "Skyrim".into(),
                    icon_hash: None,
                    steam_app_ids: vec!["489830".into()],
                    rules: vec![
                        rule("skyrimse.exe", GameDetectionRuleOs::Win32, false, None),
                        rule(
                            "skyrimlauncher.exe",
                            GameDetectionRuleOs::Win32,
                            false,
                            None,
                        ),
                    ],
                },
                GameDetectionEntry {
                    id: "steam-with-launcher".into(),
                    name: "Launcher Game".into(),
                    icon_hash: None,
                    steam_app_ids: vec!["99999".into()],
                    rules: vec![
                        GameDetectionRule {
                            path: "socialclub/bootstrapper.exe".into(),
                            os: GameDetectionRuleOs::Win32,
                            exact_name: false,
                            args: None,
                            is_launcher: true,
                        },
                        rule("game/play.exe", GameDetectionRuleOs::Win32, false, None),
                    ],
                },
                GameDetectionEntry {
                    id: "screencheat".into(),
                    name: "Screencheat".into(),
                    icon_hash: None,
                    steam_app_ids: vec![],
                    rules: vec![rule(
                        "screencheat.exe",
                        GameDetectionRuleOs::Win32,
                        false,
                        None,
                    )],
                },
                GameDetectionEntry {
                    id: "collision-a".into(),
                    name: "Game A".into(),
                    icon_hash: None,
                    steam_app_ids: vec![],
                    rules: vec![rule(
                        "folder-a/game.exe",
                        GameDetectionRuleOs::Win32,
                        false,
                        None,
                    )],
                },
                GameDetectionEntry {
                    id: "collision-b".into(),
                    name: "Game B".into(),
                    icon_hash: None,
                    steam_app_ids: vec![],
                    rules: vec![rule(
                        "folder-b/game.exe",
                        GameDetectionRuleOs::Win32,
                        false,
                        None,
                    )],
                },
            ],
        }
    }

    #[test]
    fn matches_standalone_tft_unreal_binary_by_path_suffix() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let matched = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(
                        r"C:\Riot Games\Teamfight Tactics\Live\TFT\Binaries\Win64\TFTClient-Win64-Shipping.exe",
                    ),
                    executable: Some("TFTClient-Win64-Shipping.exe"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("TFT should match");
        assert_eq!(matched.name, "Teamfight Tactics");
        assert_eq!(matched.id.as_deref(), Some("1544195652903247973"));
    }

    #[test]
    fn path_suffix_distinguishes_games_sharing_an_executable_name() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let matched_a = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(r"D:\Games\Folder-A\game.exe"),
                    executable: Some("game.exe"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Game A should match");
        assert_eq!(matched_a.name, "Game A");

        let wrong_dir = matcher.match_candidate(
            ProcessCandidate {
                path: Some(r"D:\Games\Other\game.exe"),
                executable: Some("game.exe"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(wrong_dir.is_none());
    }

    #[test]
    fn command_line_arguments_select_between_shared_executables() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let tf2 = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(r"C:\Steam\hl2.exe"),
                    executable: Some("hl2.exe"),
                    args: Some("-steam -game tf -novid"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("TF2 should match");
        assert_eq!(tf2.name, "Team Fortress 2");

        let gmod = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(r"C:\Steam\hl2.exe"),
                    executable: Some("hl2.exe"),
                    args: Some("-game garrysmod"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Garry's Mod should match");
        assert_eq!(gmod.name, "Garry's Mod");

        // Whole-word check: `-game tf2` must not match `-game tf`.
        let partial = matcher.match_candidate(
            ProcessCandidate {
                path: Some(r"C:\Steam\hl2.exe"),
                executable: Some("hl2.exe"),
                args: Some("-game tf2"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(partial.is_none());
    }

    #[test]
    fn matches_modded_minecraft_on_linux_even_with_launcher_in_args() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let matched = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some("/usr/lib/jvm/java-21/bin/java"),
                    executable: Some("java"),
                    args: Some("-Xmx4G org.prismlauncher.EntryPoint --username Steve"),
                    windows_binary: false,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Prism Launcher Minecraft should match");
        assert_eq!(matched.name, "Minecraft");
    }

    #[test]
    fn matches_native_linux_steam_game_by_steam_app_id() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let matched = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some("/home/user/.steam/steamapps/common/Counter-Strike Global Offensive/game/bin/linuxsteamrt64/cs2"),
                    executable: Some("cs2"),
                    steam_app_id: Some("730"),
                    windows_binary: false,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Native Linux CS2 should match by Steam AppId");
        assert_eq!(matched.name, "Counter-Strike 2");
        assert_eq!(matched.detection_score, STEAM_APP_ID_SCORE);
    }

    #[test]
    fn basename_fallback_matches_unique_game_when_open_process_is_denied() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();

        // Unique binary (e.g. Vanguard-protected TFT with OpenProcess denied): matches.
        let matched = matcher
            .match_candidate(
                ProcessCandidate {
                    path: None,
                    executable: Some("TFTClient-Win64-Shipping.exe"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Unique executable should match without full path");
        assert_eq!(matched.name, "Teamfight Tactics");

        // Ambiguous binary shared by Game A and Game B: refuses to guess.
        let ambiguous = matcher.match_candidate(
            ProcessCandidate {
                path: None,
                executable: Some("game.exe"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(ambiguous.is_none());
    }

    #[test]
    fn parses_steam_reaper_app_id() {
        let argv: Vec<String> = vec![
            "/home/user/.steam/ubuntu12_32/reaper",
            "SteamLaunch",
            "AppId=730",
            "--",
            "/home/user/.steam/steamapps/common/cs2/cs2.sh",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(parse_steam_reaper_app_id(&argv), Some("730"));

        let daw_reaper = vec!["reaper".into(), "/path/to/project.rpp".into()];
        assert_eq!(parse_steam_reaper_app_id(&daw_reaper), None);
    }

    #[test]
    fn manual_allow_and_deny_precedence() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let mut settings = RecordingSettings::default();
        settings.allowed_games.push(RecordingAllowedGame {
            id: "manual:tft".into(),
            name: "Custom TFT".into(),
            executable: Some("TFTClient-Win64-Shipping.exe".into()),
            path: Some(r"C:\Riot Games\Teamfight Tactics\Live\TFT\Binaries\Win64\TFTClient-Win64-Shipping.exe".into()),
            window_class: None,
            icon_url: None,
        });

        let allowed = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(r"C:\Riot Games\Teamfight Tactics\Live\TFT\Binaries\Win64\TFTClient-Win64-Shipping.exe"),
                    executable: Some("TFTClient-Win64-Shipping.exe"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Manual allow should win");
        assert!(allowed.manual);
        assert_eq!(allowed.name, "Custom TFT");

        settings
            .denied_games
            .push(settings.allowed_games[0].clone());
        let denied = matcher.match_candidate(
            ProcessCandidate {
                path: Some(r"C:\Riot Games\Teamfight Tactics\Live\TFT\Binaries\Win64\TFTClient-Win64-Shipping.exe"),
                executable: Some("TFTClient-Win64-Shipping.exe"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(denied.is_none());
    }

    #[test]
    fn launcher_rules_suppress_steam_app_id_and_unflagged_launchers_are_blocked() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();

        // Flagged is_launcher executable sharing SteamAppId must not fall back to SteamAppId.
        let suppressed = matcher.match_candidate(
            ProcessCandidate {
                path: Some(r"C:\Games\SocialClub\bootstrapper.exe"),
                executable: Some("bootstrapper.exe"),
                steam_app_id: Some("99999"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(suppressed.is_none());

        // Unflagged launcher executable name must still be blocked.
        let skyrim_launcher = matcher.match_candidate(
            ProcessCandidate {
                path: Some(r"C:\Steam\Skyrim\SkyrimLauncher.exe"),
                executable: Some("SkyrimLauncher.exe"),
                steam_app_id: Some("489830"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(skyrim_launcher.is_none());

        // Games with "cheat" in the title/exe (e.g. Screencheat) are no longer blocked.
        let screencheat = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some(r"C:\Steam\Screencheat\Screencheat.exe"),
                    executable: Some("Screencheat.exe"),
                    title: Some("Screencheat"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Screencheat should match");
        assert_eq!(screencheat.name, "Screencheat");
    }

    #[test]
    fn basename_fallback_rejects_shared_runtimes_like_javaw() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let settings = RecordingSettings::default();
        let javaw = matcher.match_candidate(
            ProcessCandidate {
                path: None,
                executable: Some("javaw.exe"),
                windows_binary: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(javaw.is_none());
    }

    #[test]
    fn relative_manual_wine_paths_still_match_resolved_paths() {
        let matcher = Matcher::from_catalog(&sample_catalog());
        let mut settings = RecordingSettings::default();
        settings.allowed_games.push(RecordingAllowedGame {
            id: "manual:wine".into(),
            name: "Legacy Wine Game".into(),
            executable: Some("CustomGame.exe".into()),
            path: Some("bin/CustomGame.exe".into()),
            window_class: None,
            icon_url: None,
        });

        let matched = matcher
            .match_candidate(
                ProcessCandidate {
                    path: Some("/home/user/.steam/steamapps/common/Custom/bin/CustomGame.exe"),
                    executable: Some("CustomGame.exe"),
                    windows_binary: true,
                    ..Default::default()
                },
                &settings,
            )
            .expect("Legacy relative Wine path should still match");
        assert!(matched.manual);
        assert_eq!(matched.name, "Legacy Wine Game");
    }
}
