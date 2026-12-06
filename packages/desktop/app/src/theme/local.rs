//! Themes kept as files in the themes folder (`<data dir>/themes`): Alloy
//! theme files, as Export writes them, listed after the account's themes on
//! this device only. The app doesn't edit them; saving the file updates the
//! theme, and Duplicate copies one into the account.
//!
//! A theme's id comes from its file name, so choosing a local theme survives
//! restarts and syncs to other devices that have the same file. Devices
//! without it show Alloy instead, as for any id they don't know.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, Global, Task};

use super::custom::{self, CustomTheme, CustomVariant, ThemeDraft};
use super::{AlloyTheme, Appearance, ThemeFamily};
use crate::i18n::{t, tf};

const FOLDER: &str = "themes";
const ID_PREFIX: &str = "local-";
/// Leaves room for the prefix and a variant id within the 80 characters the
/// account allows a synced variant id.
const SLUG_MAX_LENGTH: usize = 48;
/// A folder with more files loads the first this many, by name.
const MAX_FILES: usize = 200;
/// Files change in several steps while an editor saves, so a rescan waits
/// for the writes to stop.
const RELOAD_DELAY: Duration = Duration::from_millis(200);

/// A theme read from the themes folder, as its card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalTheme {
    pub family: ThemeFamily,
    pub path: PathBuf,
}

/// What reading the themes folder found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalScan {
    pub themes: Vec<LocalTheme>,
    /// One line per file that didn't load: `aurora.json: This isn't valid
    /// JSON.`
    pub errors: Vec<String>,
}

/// The themes folder, and what keeps it watched.
struct LocalThemes {
    folder: PathBuf,
    /// Dropping the watcher stops watching, so the global owns it.
    _watcher: Option<notify::RecommendedWatcher>,
    /// The task that reloads after changes; dropping it stops the reloads.
    _task: Option<Task<()>>,
}

impl Global for LocalThemes {}

/// The themes folder inside the app's data folder.
pub fn folder(data: &Path) -> PathBuf {
    data.join(FOLDER)
}

/// Loads the themes folder before the first frame, so a chosen local theme
/// shows at once, then watches it for changes.
pub fn init(data: &Path, cx: &mut App) {
    let folder = folder(data);
    if let Err(error) = std::fs::create_dir_all(&folder) {
        log::warn!(
            "[theme] Couldn't create the themes folder {}: {error}",
            folder.display()
        );
    }
    show(scan(&folder), cx);
    let (watcher, task) = watch(&folder, cx);
    cx.set_global(LocalThemes {
        folder,
        _watcher: watcher,
        _task: task,
    });
}

/// Watches the themes folder for the life of the app. A save shows up without
/// a restart, so the file stays the source of truth, as Export leaves it. The
/// caller keeps the watcher and the reloading task alive.
fn watch(folder: &Path, cx: &mut App) -> (Option<notify::RecommendedWatcher>, Option<Task<()>>) {
    use futures::StreamExt as _;
    use notify::Watcher as _;

    let (sender, mut changes) = futures::channel::mpsc::unbounded::<()>();
    // The watcher reports on its own thread, so hand each change to the app.
    let handler = move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !matches!(event.kind, notify::EventKind::Access(_))
        {
            let _ = sender.unbounded_send(());
        }
    };
    let unwatched = |error: notify::Error| {
        log::warn!(
            "[theme] Couldn't watch the themes folder {}: {error}",
            folder.display()
        );
        (None, None)
    };
    let mut watcher = match notify::recommended_watcher(handler) {
        Ok(watcher) => watcher,
        Err(error) => return unwatched(error),
    };
    if let Err(error) = watcher.watch(folder, notify::RecursiveMode::NonRecursive) {
        return unwatched(error);
    }
    let folder = folder.to_owned();
    // One scan at a time, so an older one can't land after a newer one.
    let task = cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            cx.background_executor().timer(RELOAD_DELAY).await;
            // A save arrives as several events; one scan covers them all.
            while changes.try_recv().is_ok() {}
            let scanning = folder.clone();
            let found = cx
                .background_executor()
                .spawn(async move { scan(&scanning) })
                .await;
            cx.update(|cx| show(found, cx));
        }
    });
    (Some(watcher), Some(task))
}

/// Shows a new scan of the themes folder, unless nothing changed.
fn show(found: LocalScan, cx: &mut App) {
    let theme = cx.global::<AlloyTheme>();
    if theme.local != found.themes || theme.local_errors != found.errors {
        AlloyTheme::update(cx, |theme| theme.set_local(found));
    }
}

/// Opens the themes folder in the file manager, creating it first if it was
/// removed.
pub fn open_folder(cx: &App) {
    let Some(state) = cx.try_global::<LocalThemes>() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(&state.folder) {
        log::warn!(
            "[theme] Couldn't create the themes folder {}: {error}",
            state.folder.display()
        );
        return;
    }
    if let Err(error) = open::that_detached(&state.folder) {
        log::warn!(
            "[theme] Couldn't open the themes folder {}: {error}",
            state.folder.display()
        );
    }
}

/// Reads every `.json` file in `folder`, in file name order. A missing folder
/// has no themes.
pub fn scan(folder: &Path) -> LocalScan {
    let mut found = LocalScan::default();
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!(
                    "[theme] Couldn't read the themes folder {}: {error}",
                    folder.display()
                );
            }
            return found;
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
                && path.is_file()
        })
        .collect();
    paths.sort();
    for path in paths.into_iter().take(MAX_FILES) {
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let loaded = theme_id(&file).and_then(|id| {
            if found.themes.iter().any(|theme| theme.family.id == id) {
                return Err(t("Another theme file has the same name.").to_string());
            }
            load(&path).map(|draft| family(&id, draft))
        });
        match loaded {
            Ok(family) => found.themes.push(LocalTheme { family, path }),
            Err(error) => found
                .errors
                .push(tf("{file}: {error}", &[("file", &file), ("error", &error)]).to_string()),
        }
    }
    found
}

fn load(path: &Path) -> Result<ThemeDraft, String> {
    let unreadable = || t("Couldn't read this file.").to_string();
    let size = std::fs::metadata(path).map_err(|_| unreadable())?.len();
    if size > custom::THEME_SOURCE_MAX_BYTES as u64 {
        return Err(t("Theme files can be at most 256 KB.").to_string());
    }
    let text = std::fs::read_to_string(path).map_err(|_| unreadable())?;
    // Some Windows editors start UTF-8 files with a byte order mark.
    custom::parse_source(text.strip_prefix('\u{feff}').unwrap_or(&text))
}

/// `local-` and the file name, minus `.json` or `.alloy-theme.json`, as a
/// lowercase slug: `Rosé Pine.json` is `local-ros-pine`.
fn theme_id(file: &str) -> Result<String, String> {
    let stem = strip_suffix_ignore_case(file, ".json");
    let stem = strip_suffix_ignore_case(stem, ".alloy-theme");
    let mut slug = String::new();
    for character in stem.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(SLUG_MAX_LENGTH);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        return Err(t("Theme file names need a letter or number.").to_string());
    }
    Ok(format!("{ID_PREFIX}{slug}"))
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> &'a str {
    let split = text.len().wrapping_sub(suffix.len());
    match text.get(split..) {
        Some(end) if end.eq_ignore_ascii_case(suffix) => &text[..split],
        _ => text,
    }
}

/// The file's theme as a card, its variants numbered by appearance (`light`,
/// `dark`, `dark-2`) so a choice keeps pointing at the same one.
fn family(id: &str, draft: ThemeDraft) -> ThemeFamily {
    let mut variants: Vec<CustomVariant> = Vec::new();
    for variant in draft.variants {
        let base = match variant.appearance {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        };
        let number = 1 + variants
            .iter()
            .filter(|existing| existing.appearance == variant.appearance)
            .count();
        let variant_id = match number {
            1 => base.to_owned(),
            _ => format!("{base}-{number}"),
        };
        variants.push(CustomVariant {
            id: variant_id,
            ..variant
        });
    }
    let theme = CustomTheme {
        id: id.to_owned(),
        name: draft.name,
        variants,
        guided: false,
    };
    ThemeFamily {
        custom: false,
        local: true,
        ..custom::family(&theme)
    }
}
