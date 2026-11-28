//! Keeps the theme in step with this device and the account: the choice of
//! mode and variants (`theme-storage.ts`, `theme-account-sync.tsx`) and the
//! user's own themes (`account-themes.ts`).
//!
//! The choice is saved to `preferences.json` at once and, while syncing is
//! on, to the account 800ms after the last change, one request at a time.
//! A session that brings a different saved choice applies it unless a save
//! is still outstanding. Custom themes are cached per server, so the first
//! frame shows them before the account answers.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::custom::{self, CustomTheme};
use super::{AlloyTheme, Appearance, DEFAULT_DARK, DEFAULT_LIGHT, ThemeColors, ThemeMode};
use super::{ThemePreferences, ThemePreview};
use crate::api::SessionUser;
use crate::app::AppState;
use crate::preferences::Preferences;
use crate::runtime;

const SAVE_DELAY: Duration = Duration::from_millis(800);
const REVALIDATE_INTERVAL: Duration = Duration::from_secs(30);
/// `native.themes`: each server's custom themes, by origin.
const THEMES_KEY: &str = "themes";

/// The part of the choice the account's devices share
/// (`SyncedThemePreferences`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Synced {
    pub mode: ThemeMode,
    pub light: String,
    pub dark: String,
}

impl Synced {
    fn of(preferences: &ThemePreferences) -> Self {
        Self {
            mode: preferences.mode,
            light: preferences.light.clone(),
            dark: preferences.dark.clone(),
        }
    }
}

struct ThemeSync {
    /// Bumped around every theme write, so a list that started loading
    /// before one doesn't replace what it saved.
    revision: u64,
    timer: Option<Task<()>>,
    saving: bool,
    queued: Option<Synced>,
    /// The user and saved choice the last session brought.
    seen: Option<(String, Option<String>)>,
    last_read: Instant,
    origin: Option<String>,
    _watcher: Option<Entity<Watcher>>,
}

impl Default for ThemeSync {
    fn default() -> Self {
        Self {
            revision: 0,
            timer: None,
            saving: false,
            queued: None,
            seen: None,
            last_read: Instant::now(),
            origin: None,
            _watcher: None,
        }
    }
}

impl Global for ThemeSync {}

/// Revalidates when the window comes back into focus, as the web app does on
/// `visibilitychange`.
struct Watcher {
    _activation: Subscription,
}

fn state(cx: &mut App) -> &mut ThemeSync {
    cx.default_global::<ThemeSync>()
}

fn preferences(cx: &App) -> Option<std::sync::Arc<Preferences>> {
    cx.try_global::<AppState>()
        .map(|state| state.preferences.clone())
}

/// Shows the custom themes cached for the server the app is about to open,
/// before any window paints.
pub fn restore(preferences: &Preferences, cx: &mut App) {
    let Some(origin) = preferences.current_server() else {
        return;
    };
    let themes = cached_themes(preferences, &origin);
    if !themes.is_empty() {
        AlloyTheme::update(cx, |theme| theme.set_custom(themes));
    }
    state(cx).origin = Some(origin);
}

/// Starts syncing with the account the main window just signed in to.
pub fn start(window: &mut Window, cx: &mut App) {
    let Some(connection) = cx.global::<AppState>().connection.clone() else {
        return;
    };
    let origin = connection.api.origin_string();
    if state(cx).origin.as_deref() != Some(origin.as_str()) {
        let themes = preferences(cx)
            .map(|preferences| cached_themes(&preferences, &origin))
            .unwrap_or_default();
        AlloyTheme::update(cx, |theme| theme.set_custom(themes));
    }
    let watcher = cx.new(|cx: &mut Context<Watcher>| Watcher {
        _activation: cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                revalidate(cx);
            }
        }),
    });
    let sync = state(cx);
    sync.origin = Some(origin);
    sync.seen = None;
    sync.last_read = Instant::now();
    sync._watcher = Some(watcher);
    load_account_themes(cx);
    session_changed(&connection.user, cx);
}

/// A session arrived: applies the choice it carries, or seeds the account
/// with this device's when it has none.
pub fn session_changed(user: &SessionUser, cx: &mut App) {
    let saved = user.theme_preferences.clone();
    let seen = Some((user.id.clone(), saved.as_ref().map(Value::to_string)));
    let sync = state(cx);
    if sync.seen == seen {
        return;
    }
    sync.seen = seen;
    if sync.timer.is_some() || sync.saving || sync.queued.is_some() {
        return;
    }
    match saved.and_then(|saved| serde_json::from_value::<Synced>(saved).ok()) {
        Some(saved) => apply_synced(saved, cx),
        None => {
            let preferences = cx.global::<AlloyTheme>().preferences.clone();
            if preferences.sync {
                schedule_save(Synced::of(&preferences), cx);
            }
        }
    }
}

fn revalidate(cx: &mut App) {
    let sync = state(cx);
    if sync.last_read.elapsed() < REVALIDATE_INTERVAL {
        return;
    }
    sync.last_read = Instant::now();
    crate::settings::user::refresh_session(cx);
    load_account_themes(cx);
}

fn apply_synced(saved: Synced, cx: &mut App) {
    let preferences = cx.global::<AlloyTheme>().preferences.clone();
    if !preferences.sync || Synced::of(&preferences) == saved {
        return;
    }
    let next = ThemePreferences {
        mode: saved.mode,
        light: saved.light,
        dark: saved.dark,
        ..preferences
    };
    persist_preferences(&next, cx);
    AlloyTheme::update(cx, |theme| theme.preferences = next);
}

fn persist_preferences(next: &ThemePreferences, cx: &App) {
    if let Some(preferences) = preferences(cx) {
        preferences.set_theme(next);
    }
}

/// Saves the choice on this device and, while syncing, to the account.
fn save_preferences(next: ThemePreferences, cx: &mut App) {
    persist_preferences(&next, cx);
    let synced = next.sync.then(|| Synced::of(&next));
    AlloyTheme::update(cx, |theme| theme.preferences = next);
    if let Some(synced) = synced {
        schedule_save(synced, cx);
    }
}

fn schedule_save(synced: Synced, cx: &mut App) {
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(|cx| {
            state(cx).timer = None;
            flush_save(cx);
        });
    });
    let sync = state(cx);
    sync.queued = Some(synced);
    sync.timer = Some(timer);
}

/// Sends the latest queued choice; a save already in flight sends it when
/// it finishes.
fn flush_save(cx: &mut App) {
    let sync = state(cx);
    if sync.saving {
        return;
    }
    let Some(next) = sync.queued.take() else {
        return;
    };
    let Some(api) = AppState::api(cx) else { return };
    let Ok(body) = serde_json::to_value(&next) else {
        return;
    };
    state(cx).saving = true;
    let task = runtime::io(async move { api.update_theme_preferences(&body).await });
    cx.spawn(async move |cx| {
        if let Err(error) = task.await {
            log::warn!("[theme] Couldn't save theme: {error:#}");
        }
        cx.update(|cx| {
            let sync = state(cx);
            sync.saving = false;
            if sync.queued.is_some() && sync.timer.is_none() {
                flush_save(cx);
            }
        });
    })
    .detach();
}

pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    let preferences = cx.global::<AlloyTheme>().preferences.clone();
    save_preferences(
        ThemePreferences {
            mode,
            ..preferences
        },
        cx,
    );
}

pub fn set_sync(enabled: bool, cx: &mut App) {
    let preferences = cx.global::<AlloyTheme>().preferences.clone();
    save_preferences(
        ThemePreferences {
            sync: enabled,
            ..preferences
        },
        cx,
    );
}

fn with_variant(
    mut preferences: ThemePreferences,
    id: &str,
    appearance: Appearance,
) -> ThemePreferences {
    match appearance {
        Appearance::Light => preferences.light = id.to_owned(),
        Appearance::Dark => preferences.dark = id.to_owned(),
    }
    preferences
}

/// Uses one variant for its appearance (`selectThemeVariant`).
pub fn select_variant(id: &str, cx: &mut App) {
    let theme = cx.global::<AlloyTheme>();
    let Some(variant) = theme
        .families
        .iter()
        .flat_map(|family| family.variants.iter())
        .find(|variant| variant.id == id)
    else {
        return;
    };
    let next = with_variant(theme.preferences.clone(), &variant.id, variant.appearance);
    save_preferences(next, cx);
}

/// Uses a theme for both modes: its first variant of each appearance
/// (`selectThemeFamily`).
pub fn select_family(id: &str, cx: &mut App) {
    let theme = cx.global::<AlloyTheme>();
    let Some(family) = theme.families.iter().find(|family| family.id == id) else {
        return;
    };
    let mut next = theme.preferences.clone();
    for appearance in [Appearance::Light, Appearance::Dark] {
        if let Some(variant) = family
            .variants
            .iter()
            .find(|variant| variant.appearance == appearance)
        {
            next = with_variant(next, &variant.id, appearance);
        }
    }
    save_preferences(next, cx);
}

/// Shows `colors` in `appearance` until [`end_preview`], without storing
/// anything.
pub fn preview(appearance: Appearance, colors: ThemeColors, cx: &mut App) {
    let preview = Some(ThemePreview { appearance, colors });
    if cx.global::<AlloyTheme>().preview != preview {
        AlloyTheme::update(cx, |theme| theme.preview = preview);
    }
}

pub fn end_preview(cx: &mut App) {
    if cx.global::<AlloyTheme>().preview.is_some() {
        AlloyTheme::update(cx, |theme| theme.preview = None);
    }
}

fn load_account_themes(cx: &mut App) {
    let Some(api) = AppState::api(cx) else { return };
    let started = state(cx).revision;
    let task = runtime::io(async move { api.user_themes().await });
    cx.spawn(async move |cx| match task.await {
        Ok(themes) => cx.update(|cx| {
            if state(cx).revision != started {
                return;
            }
            set_custom_themes(themes.iter().map(custom::from_account).collect(), cx);
        }),
        Err(error) => log::warn!("[theme] Couldn't load custom themes: {error:#}"),
    })
    .detach();
}

fn set_custom_themes(themes: Vec<CustomTheme>, cx: &mut App) {
    if cx.global::<AlloyTheme>().custom == themes {
        return;
    }
    cache_themes(&themes, cx);
    AlloyTheme::update(cx, |theme| theme.set_custom(themes));
}

/// Saves a theme to the account, then shows it (`saveAccountTheme`).
pub fn save_theme(theme: CustomTheme, cx: &mut App) -> Task<anyhow::Result<CustomTheme>> {
    let Some(api) = AppState::api(cx) else {
        return Task::ready(Err(anyhow::anyhow!("Not signed in")));
    };
    state(cx).revision += 1;
    let input = custom::to_account(&theme);
    let task = runtime::io(async move { api.save_user_theme(&input).await });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            state(cx).revision += 1;
            let saved = custom::from_account(&result?);
            save_custom_theme(saved.clone(), cx);
            Ok(saved)
        })
    })
}

/// Stores a saved theme. A mode whose variant the edit removed moves to the
/// theme's first variant for that appearance, or back to Alloy.
fn save_custom_theme(theme: CustomTheme, cx: &mut App) {
    let current = cx.global::<AlloyTheme>();
    let mut themes = current.custom.clone();
    match themes.iter_mut().find(|candidate| candidate.id == theme.id) {
        Some(existing) => *existing = theme.clone(),
        None => themes.push(theme.clone()),
    }
    let family = custom::family(&theme);
    let mut next = current.preferences.clone();
    let mut moved = false;
    for appearance in [Appearance::Light, Appearance::Dark] {
        let chosen = match appearance {
            Appearance::Light => &next.light,
            Appearance::Dark => &next.dark,
        };
        let kept = family
            .variants
            .iter()
            .any(|variant| &variant.id == chosen && variant.appearance == appearance);
        if !chosen.starts_with(&format!("{}:", theme.id)) || kept {
            continue;
        }
        let fallback = family
            .variants
            .iter()
            .find(|variant| variant.appearance == appearance)
            .map_or_else(
                || default_variant(appearance).to_owned(),
                |variant| variant.id.clone(),
            );
        next = with_variant(next, &fallback, appearance);
        moved = true;
    }
    cache_themes(&themes, cx);
    AlloyTheme::update(cx, |theme| theme.set_custom(themes));
    if moved {
        save_preferences(next, cx);
    }
}

fn default_variant(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Light => DEFAULT_LIGHT,
        Appearance::Dark => DEFAULT_DARK,
    }
}

/// Deletes a theme from the account; modes that used it go back to Alloy
/// (`deleteAccountTheme`).
pub fn delete_theme(id: String, cx: &mut App) -> Task<anyhow::Result<()>> {
    let Some(api) = AppState::api(cx) else {
        return Task::ready(Err(anyhow::anyhow!("Not signed in")));
    };
    state(cx).revision += 1;
    let task = {
        let id = id.clone();
        runtime::io(async move { api.delete_user_theme(&id).await })
    };
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            state(cx).revision += 1;
            result?;
            delete_custom_theme(&id, cx);
            Ok(())
        })
    })
}

fn delete_custom_theme(id: &str, cx: &mut App) {
    let current = cx.global::<AlloyTheme>();
    let used: Vec<String> = current
        .families
        .iter()
        .find(|family| family.id == id)
        .map(|family| {
            family
                .variants
                .iter()
                .map(|variant| variant.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let themes: Vec<CustomTheme> = current
        .custom
        .iter()
        .filter(|theme| theme.id != id)
        .cloned()
        .collect();
    let mut next = current.preferences.clone();
    if used.contains(&next.light) {
        next.light = DEFAULT_LIGHT.to_owned();
    }
    if used.contains(&next.dark) {
        next.dark = DEFAULT_DARK.to_owned();
    }
    cache_themes(&themes, cx);
    AlloyTheme::update(cx, |theme| theme.set_custom(themes));
    save_preferences(next, cx);
}

fn cached_themes(preferences: &Preferences, origin: &str) -> Vec<CustomTheme> {
    let stored = preferences
        .value::<HashMap<String, Vec<Value>>>(THEMES_KEY)
        .unwrap_or_default();
    let themes = stored
        .get(origin)
        .map(|themes| {
            themes
                .iter()
                .filter_map(|theme| serde_json::from_value(theme.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    custom::normalize_stored(themes)
}

fn cache_themes(themes: &[CustomTheme], cx: &mut App) {
    let Some(origin) = state(cx).origin.clone() else {
        return;
    };
    let Some(preferences) = preferences(cx) else {
        return;
    };
    let mut stored = preferences
        .value::<HashMap<String, Value>>(THEMES_KEY)
        .unwrap_or_default();
    if themes.is_empty() {
        stored.remove(&origin);
    } else {
        stored.insert(
            origin,
            serde_json::to_value(themes).unwrap_or(Value::Array(Vec::new())),
        );
    }
    preferences.set_value(THEMES_KEY, &stored);
}
