//! The pages behind each route, and the overlays (clip viewer, settings)
//! that open above them.

pub mod clip_editor;
pub mod feed;
pub mod game;
pub mod games;
pub mod library;
pub mod profile;
pub mod tag;

use gpui_kit::*;

use crate::api::{MediaFilter, StorageUsage};
use crate::app::AppState;
use crate::format;
use crate::i18n::{t, tf};
use crate::router::Route;
use crate::runtime;
use crate::theme::{ActivePalette, Palette};
use crate::ui::TextScale;
use crate::ui::controls::progress_toned;

pub struct Page {
    pub view: AnyView,
}

pub fn build(route: &Route, window: &mut Window, cx: &mut App) -> Page {
    let view: AnyView = match route {
        Route::Home => cx
            .new(|cx| feed::FeedPage::new(MediaFilter::Video, cx))
            .into(),
        Route::Screenshots => cx
            .new(|cx| feed::FeedPage::new(MediaFilter::Image, cx))
            .into(),
        Route::Games => cx.new(|cx| games::GamesPage::new(window, cx)).into(),
        Route::Game { slug, media } => cx
            .new(|cx| game::GamePage::new(slug.clone(), *media, window, cx))
            .into(),
        Route::Profile { username, tab } => cx
            .new(|cx| profile::ProfilePage::new(username.clone(), *tab, window, cx))
            .into(),
        Route::Tag { tag } => cx
            .new(|cx| tag::TagPage::new(tag.clone(), window, cx))
            .into(),
        Route::Library => cx.new(|cx| library::LibraryPage::new(window, cx)).into(),
        Route::LibraryCapture { id } => cx
            .new(|cx| {
                clip_editor::ClipEditorPage::new(
                    clip_editor::EditorTarget::Capture(id.clone()),
                    window,
                    cx,
                )
            })
            .into(),
        Route::LibraryClip { id } => cx
            .new(|cx| {
                clip_editor::ClipEditorPage::new(
                    clip_editor::EditorTarget::Clip(id.clone()),
                    window,
                    cx,
                )
            })
            .into(),
    };
    Page { view }
}

struct StorageCache(Option<StorageUsage>, bool);

impl Global for StorageCache {}

/// The account menu's storage line and bar (`StorageQuotaCompact`). Shows
/// nothing used until the first fetch lands, as the web does.
pub fn storage_quota_compact(cx: &mut App) -> impl IntoElement {
    let p = cx.palette().clone();
    let cached = cx
        .try_global::<StorageCache>()
        .map(|cache| (cache.0.clone(), cache.1));
    if cached.as_ref().is_none_or(|(_, fetched)| !fetched) {
        cx.set_global(StorageCache(cached.and_then(|(usage, _)| usage), true));
        if let Some(api) = AppState::api(cx) {
            let task = runtime::io(async move { api.storage().await });
            cx.spawn(async move |cx| {
                if let Ok(usage) = task.await {
                    cx.update(|cx| {
                        cx.set_global(StorageCache(Some(usage), true));
                        cx.refresh_windows();
                    });
                }
            })
            .detach();
        }
    }
    let usage = cx
        .try_global::<StorageCache>()
        .and_then(|cache| cache.0.clone());
    let used = usage.as_ref().map_or(0, |usage| usage.used_bytes);
    let quota = usage.and_then(|usage| usage.quota_bytes);
    let tone = storage_usage_tone(used, quota, &p);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .fs_xs()
                        .medium()
                        .text_color(p.foreground_muted)
                        .child(t("Storage")),
                )
                .child(
                    div()
                        .fs_2xs()
                        .text_color(tone.unwrap_or(p.foreground_faint))
                        .child(storage_usage_label(used, quota)),
                ),
        )
        .child(progress_toned(
            storage_usage_fraction(used, quota),
            tone.unwrap_or(p.accent),
            &p,
        ))
}

/// `formatUsage`: "1.2 GiB used" without a quota, "1.2 GiB / 5 GiB" with one.
pub fn storage_usage_label(used: u64, quota: Option<u64>) -> SharedString {
    match quota {
        None => tf("{used} used", &[("used", &format::bytes(used))]),
        Some(quota) => format!("{} / {}", format::bytes(used), format::bytes(quota)).into(),
    }
}

/// `storageUsagePercent` as a fraction, in whole percent.
pub fn storage_usage_fraction(used: u64, quota: Option<u64>) -> f32 {
    match quota.filter(|quota| *quota > 0) {
        Some(quota) => ((used as f64 / quota as f64 * 100.).round().min(100.) / 100.) as f32,
        None => 0.,
    }
}

/// `storageUsageTone`: warning from 80% of the quota, danger from 95%.
pub fn storage_usage_tone(used: u64, quota: Option<u64>, p: &Palette) -> Option<Hsla> {
    let ratio = used as f64 / quota.filter(|quota| *quota > 0)? as f64;
    if ratio >= 0.95 {
        Some(p.danger)
    } else if ratio >= 0.8 {
        Some(p.warning)
    } else {
        None
    }
}

/// Bumped whenever clips change on the server through this app: uploads,
/// edits, and deletes (`invalidateClipCaches`). Clip lists observe it to
/// refetch.
#[derive(Clone, Copy, Default)]
pub struct ClipsRevision(u64);

impl Global for ClipsRevision {}

/// Marks every clip list, the game lists and pages, and the storage usage
/// stale.
pub fn invalidate_clips(cx: &mut App) {
    let revision = cx.try_global::<ClipsRevision>().map_or(0, |r| r.0);
    cx.set_global(ClipsRevision(revision + 1));
    invalidate_games(cx);
    invalidate_storage(cx);
}

/// Bumped whenever games change through this app, and with every clip
/// change, whose invalidation covers the game queries on the web too
/// (`invalidateGameQueries`). The games list and game pages observe it to
/// refetch.
#[derive(Clone, Copy, Default)]
pub struct GamesRevision(u64);

impl Global for GamesRevision {}

/// Marks the games list and every game page stale.
pub fn invalidate_games(cx: &mut App) {
    let revision = cx.try_global::<GamesRevision>().map_or(0, |r| r.0);
    cx.set_global(GamesRevision(revision + 1));
}

/// Clears the cached storage usage, so the next render fetches it again.
pub fn invalidate_storage(cx: &mut App) {
    if let Some(cache) = cx.try_global::<StorageCache>().map(|cache| cache.0.clone()) {
        cx.set_global(StorageCache(cache, false));
    }
}
