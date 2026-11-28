//! The library's shared data (`library-data.ts`, `library-entries.ts`,
//! `library-search.ts`, `local-clip-media.ts`): the capture library snapshot
//! from the desktop runtime, the signed-in user's uploads, and the game
//! lookups that name local captures, merged into the grid's entries. The
//! grid and the editors read one [`LibraryStore`], so prev/next in an editor
//! walks the list the grid showed.

use std::collections::{HashMap, HashSet};

pub use alloy_desktop::capture_library::{
    CaptureKind, CaptureSource, LibraryItem, LibrarySnapshot,
};
use gpui_kit::*;
use serde_json::Value;

use crate::api::library::{GameNameLookupResult, USER_CLIPS_PAGE_LIMIT};
use crate::api::{Clip, GameRef, MediaFilter, MediaKind, Privacy};
use crate::app::AppState;
use crate::components::metadata::privacy_option;
use crate::desktop::Desktop;
use crate::format;
use crate::i18n::t;
use crate::runtime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LibrarySort {
    #[default]
    Recent,
    Oldest,
}

impl LibrarySort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Oldest => "oldest",
        }
    }

    /// -1 sorts newest first, 1 oldest first.
    fn direction(self) -> i64 {
        match self {
            Self::Recent => -1,
            Self::Oldest => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySource {
    #[default]
    All,
    Server,
    Local,
}

/// The grid's filters. The web keeps them in the URL so the editors' prev/next
/// and "back" mirror the grid; here the store carries them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryFilters {
    pub sort: LibrarySort,
    pub source: LibrarySource,
    pub media: MediaFilter,
}

impl Default for LibraryFilters {
    fn default() -> Self {
        Self {
            sort: LibrarySort::Recent,
            source: LibrarySource::All,
            // Clips only, like the web's default.
            media: MediaFilter::Video,
        }
    }
}

/// A capture with its game resolved against the server (`LibraryItemView`).
#[derive(Clone, Debug)]
pub struct ItemView {
    pub item: LibraryItem,
    pub display_game: Option<GameRef>,
    pub display_game_icon_url: Option<String>,
    pub display_game_name: String,
    pub game_slug: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Game,
    NoGame,
}

/// A game chip in the filter bar, merging local groups and uploads by game
/// name (`LibraryGroupView`).
#[derive(Clone, Debug)]
pub struct GroupView {
    pub key: String,
    pub label: String,
    pub kind: GroupKind,
    pub icon_url: Option<String>,
    /// The local capture group keys this chip covers.
    pub local_keys: Vec<String>,
    /// The normalized game name server rows match; None for no-game.
    pub name_key: Option<String>,
    pub total_count: usize,
}

/// One cell of the combined grid (`LibraryEntry`).
#[derive(Clone, Debug)]
pub enum LibraryEntry {
    Local {
        item: ItemView,
    },
    Cloud {
        row: Clip,
        /// Every on-disk capture linked to the clip, newest first.
        local_items: Vec<LibraryItem>,
    },
}

impl LibraryEntry {
    /// When the entry sorts into the grid (`clipListedAt`).
    fn listed_at(&self) -> i64 {
        match self {
            Self::Local { item } => date_ms(&item.item.created_at),
            Self::Cloud { row, .. } => date_ms(clip_listed_at(row)),
        }
    }

    /// The newest linked capture, standing in for the clip's local copy.
    pub fn local_item(&self) -> Option<&LibraryItem> {
        match self {
            Self::Local { item } => Some(&item.item),
            Self::Cloud { local_items, .. } => local_items.first(),
        }
    }

    fn matches(&self, current: &Current) -> bool {
        match (self, current) {
            (Self::Local { item }, Current::Local(id)) => item.item.id == *id,
            (Self::Cloud { local_items, .. }, Current::Local(id)) => {
                local_items.iter().any(|item| item.id == *id)
            }
            (Self::Cloud { row, .. }, Current::Cloud(id)) => row.id == *id,
            _ => false,
        }
    }
}

/// The library item an editor shows (`CurrentLibraryEntry`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Current {
    Local(String),
    Cloud(String),
}

/// The editor's place in the grid's list (`useLibraryEntryNavigation`).
#[derive(Clone, Debug, Default)]
pub struct Navigation {
    pub current: Option<LibraryEntry>,
    pub prev: Option<LibraryEntry>,
    pub next: Option<LibraryEntry>,
    /// The local file behind the current entry.
    pub local_item: Option<LibraryItem>,
}

#[derive(Default)]
struct Uploaded {
    rows: Vec<Clip>,
    pages: usize,
    has_next: bool,
    fetching: bool,
    /// The last page request failed.
    error: bool,
    started: bool,
    generation: u64,
}

pub struct LibraryStore {
    pub filters: LibraryFilters,
    snapshot: Option<LibrarySnapshot>,
    snapshot_error: Option<String>,
    refreshing: bool,
    snapshot_generation: u64,
    /// The runtime's library revision the snapshot reflects.
    seen_revision: Option<u64>,
    username: String,
    uploaded: HashMap<LibrarySort, Uploaded>,
    games: HashMap<String, GameNameLookupResult>,
    looked_up: HashSet<String>,
    _desktop: Subscription,
    _clips: Subscription,
}

struct StoreHandle {
    owner: (String, String),
    store: Entity<LibraryStore>,
}

impl Global for StoreHandle {}

impl LibraryStore {
    /// The store for the signed-in user, created on first use and replaced
    /// when the user or server changes.
    pub fn global(cx: &mut App) -> Entity<LibraryStore> {
        let owner = (
            AppState::api(cx)
                .map(|api| api.origin_string())
                .unwrap_or_default(),
            AppState::user(cx)
                .map(|user| user.username)
                .unwrap_or_default(),
        );
        if let Some(handle) = cx.try_global::<StoreHandle>()
            && handle.owner == owner
        {
            return handle.store.clone();
        }
        let username = owner.1.clone();
        let store = cx.new(|cx| {
            let mut store = Self {
                filters: LibraryFilters::default(),
                snapshot: None,
                snapshot_error: None,
                refreshing: false,
                snapshot_generation: 0,
                seen_revision: None,
                username,
                uploaded: HashMap::new(),
                games: HashMap::new(),
                looked_up: HashSet::new(),
                _desktop: cx.observe_global::<Desktop>(|this: &mut Self, cx| this.sync_desktop(cx)),
                _clips: cx.observe_global::<crate::pages::ClipsRevision>(|this: &mut Self, cx| {
                    this.invalidate_uploads(cx)
                }),
            };
            store.sync_desktop(cx);
            store
        });
        cx.set_global(StoreHandle {
            owner,
            store: store.clone(),
        });
        store
    }

    pub fn snapshot(&self) -> Option<&LibrarySnapshot> {
        self.snapshot.as_ref()
    }

    /// Why the library couldn't be scanned, while there is no snapshot.
    pub fn error(&self) -> Option<&str> {
        if self.snapshot.is_some() {
            return None;
        }
        self.snapshot_error.as_deref()
    }

    pub fn refreshing(&self) -> bool {
        self.refreshing
    }

    /// Rescans once the runtime is up and whenever it reports a library
    /// change (a new capture, a finished download, a settings change).
    fn sync_desktop(&mut self, cx: &mut Context<Self>) {
        let desktop = cx.global::<Desktop>();
        if Desktop::runtime(cx).is_none() {
            if let Some(error) = desktop.error.clone()
                && self.snapshot_error.as_ref() != Some(&error)
            {
                self.snapshot_error = Some(error);
                cx.notify();
            }
            return;
        }
        let revision = desktop.library_revision;
        if self.seen_revision != Some(revision) {
            self.seen_revision = Some(revision);
            self.refresh(cx);
        }
    }

    /// Scans the capture library again (`invalidateLibrarySnapshot`).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.snapshot_generation += 1;
        let generation = self.snapshot_generation;
        self.refreshing = true;
        let task = Desktop::invoke("recording.getLibrary", Vec::new(), cx);
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .and_then(|value| Ok(serde_json::from_value::<LibrarySnapshot>(value)?));
            this.update(cx, |this, cx| {
                if this.snapshot_generation != generation {
                    return;
                }
                this.refreshing = false;
                match result {
                    Ok(snapshot) => {
                        this.snapshot = Some(snapshot);
                        this.snapshot_error = None;
                        this.lookup_games(cx);
                    }
                    Err(error) => {
                        log::warn!("Could not scan the capture library: {error:#}");
                        this.snapshot_error = Some(error.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Drops a deleted capture at once, so no editor selects its file while
    /// the rescan runs (`notifyLibraryCapturesChanged(id)`).
    pub fn forget_capture(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.items.retain(|item| item.id != id);
        }
        self.refresh(cx);
    }

    /// The uploads loaded so far for `sort`, starting the first page.
    pub fn uploaded(&mut self, sort: LibrarySort, cx: &mut Context<Self>) -> &[Clip] {
        if !self.uploaded.get(&sort).is_some_and(|list| list.started) {
            self.fetch_page(sort, cx);
        }
        &self.uploaded[&sort].rows
    }

    pub fn uploaded_rows(&self, sort: LibrarySort) -> &[Clip] {
        self.uploaded
            .get(&sort)
            .map(|list| list.rows.as_slice())
            .unwrap_or_default()
    }

    /// Whether every upload page for `sort` is in.
    pub fn uploads_complete(&self, sort: LibrarySort) -> bool {
        self.uploaded
            .get(&sort)
            .is_some_and(|list| list.started && !list.has_next)
    }

    pub fn uploads_loading(&self, sort: LibrarySort) -> bool {
        self.uploaded
            .get(&sort)
            .is_none_or(|list| list.fetching && list.pages == 0)
    }

    pub fn paging(&self, sort: LibrarySort) -> Paging {
        let list = self.uploaded.get(&sort);
        Paging {
            has_next: list.is_none_or(|list| list.has_next),
            fetching: list.is_some_and(|list| list.fetching),
            error: list.is_some_and(|list| list.error),
        }
    }

    /// Loads the next page of uploads, unless one is in flight or failed.
    pub fn fetch_next_page(&mut self, sort: LibrarySort, retry: bool, cx: &mut Context<Self>) {
        let Some(list) = self.uploaded.get(&sort) else {
            return self.fetch_page(sort, cx);
        };
        if list.fetching || !list.has_next || (list.error && !retry) {
            return;
        }
        self.fetch_page(sort, cx);
    }

    fn fetch_page(&mut self, sort: LibrarySort, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.username.is_empty() {
            return;
        }
        let list = self.uploaded.entry(sort).or_default();
        list.started = true;
        list.fetching = true;
        list.error = false;
        let generation = list.generation;
        let offset = list.pages * USER_CLIPS_PAGE_LIMIT as usize;
        let username = self.username.clone();
        let task =
            runtime::io(async move { api.user_clips_page(&username, sort.as_str(), offset).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let Some(list) = this.uploaded.get_mut(&sort) else {
                    return;
                };
                if list.generation != generation {
                    return;
                }
                list.fetching = false;
                match result {
                    Ok(rows) => {
                        list.has_next = rows.len() == USER_CLIPS_PAGE_LIMIT as usize;
                        list.pages += 1;
                        // Offset paging can repeat a row when an upload lands
                        // between pages (`flattenUserClipPages`).
                        for row in rows {
                            if !list.rows.iter().any(|known| known.id == row.id) {
                                list.rows.push(row);
                            }
                        }
                    }
                    Err(error) => {
                        log::warn!("Could not load uploads: {error:#}");
                        list.error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reloads every upload list from its first page (`invalidateClipCaches`).
    pub fn invalidate_uploads(&mut self, cx: &mut Context<Self>) {
        let sorts: Vec<LibrarySort> = self.uploaded.keys().copied().collect();
        for sort in sorts {
            let list = self.uploaded.entry(sort).or_default();
            let generation = list.generation + 1;
            *list = Uploaded {
                rows: std::mem::take(&mut list.rows),
                generation,
                ..Default::default()
            };
            self.refetch_from_start(sort, cx);
        }
    }

    /// Fetches the first page into a fresh list, keeping the stale rows on
    /// screen until it lands.
    fn refetch_from_start(&mut self, sort: LibrarySort, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let username = self.username.clone();
        let Some(list) = self.uploaded.get_mut(&sort) else {
            return;
        };
        list.started = true;
        list.fetching = true;
        let generation = list.generation;
        let task =
            runtime::io(async move { api.user_clips_page(&username, sort.as_str(), 0).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let Some(list) = this.uploaded.get_mut(&sort) else {
                    return;
                };
                if list.generation != generation {
                    return;
                }
                list.fetching = false;
                match result {
                    Ok(rows) => {
                        list.has_next = rows.len() == USER_CLIPS_PAGE_LIMIT as usize;
                        list.pages = 1;
                        list.rows = rows;
                    }
                    Err(_) => list.error = true,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Writes a server row the editor received into every loaded list.
    pub fn patch_clip(&mut self, row: &Clip, cx: &mut Context<Self>) {
        for list in self.uploaded.values_mut() {
            for known in &mut list.rows {
                if known.id == row.id {
                    *known = row.clone();
                }
            }
        }
        cx.notify();
    }

    pub fn remove_clip(&mut self, id: &str, cx: &mut Context<Self>) {
        for list in self.uploaded.values_mut() {
            list.rows.retain(|row| row.id != id);
        }
        cx.notify();
    }

    /// Resolves the snapshot's game names against the server's games
    /// (`useLibraryGameLookup`).
    fn lookup_games(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let mut names: Vec<String> = Vec::new();
        let groups = snapshot
            .groups
            .iter()
            .filter(|group| group.kind == "game")
            .map(|group| group.label.clone());
        let items = snapshot
            .items
            .iter()
            .filter_map(|item| item.game_name.clone());
        for name in groups.chain(items) {
            if !self.looked_up.contains(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        self.looked_up.extend(names.iter().cloned());
        let task = runtime::io(async move { api.lookup_games(names).await });
        cx.spawn(async move |this, cx| {
            let Ok(results) = task.await else { return };
            this.update(cx, |this, cx| {
                for result in results {
                    if let Some(game) = &result.game {
                        this.games.insert(game_name_key(&game.name), result.clone());
                    }
                    this.games.insert(game_name_key(&result.name), result);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The match for a game name, when the server is sure of it.
    fn confident_game(&self, name: &str) -> Option<&GameRef> {
        self.games
            .get(&game_name_key(name))
            .filter(|result| result.confidence == 1.)
            .and_then(|result| result.game.as_ref())
    }

    /// `enrichLibraryItem`.
    pub fn enrich(&self, item: &LibraryItem) -> ItemView {
        let lookup_name = item.game_name.as_deref().unwrap_or(&item.group_label);
        let display = item.source == CaptureSource::Display;
        let game = if display && item.game_name.is_none() {
            None
        } else {
            self.confident_game(lookup_name).cloned()
        };
        let display_game_name = game
            .as_ref()
            .map(|game| game.name.clone())
            .or_else(|| item.game_name.clone())
            .unwrap_or_else(|| {
                if display {
                    String::new()
                } else {
                    item.group_label.clone()
                }
            });
        // A cleanly resolved game uses the server's canonical art, so local
        // and uploaded rows look alike; the capture's own icon is the fallback.
        let server_icon = game
            .as_ref()
            .and_then(|game| game.icon_url.clone().or(game.logo_url.clone()));
        ItemView {
            display_game_icon_url: server_icon.or_else(|| item.game_icon_url.clone()),
            game_slug: game.as_ref().map(|game| game.slug.clone()),
            display_game: game,
            display_game_name,
            item: item.clone(),
        }
    }

    /// The filter bar's game chips (`buildLibraryGroups`).
    pub fn groups(&self, uploaded: &[Clip]) -> Vec<GroupView> {
        let items = self
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.items.as_slice())
            .unwrap_or_default();
        // Captures that collapsed into their uploaded clip count toward the
        // clip's chip instead (`collapsedServerCounts`).
        let server_ids: HashSet<&str> = uploaded.iter().map(|row| row.id.as_str()).collect();
        let mut collapsed: HashMap<&str, usize> = HashMap::new();
        for item in items {
            if item
                .uploaded_clip_id
                .as_deref()
                .is_some_and(|id| server_ids.contains(id))
            {
                *collapsed.entry(item.group_key.as_str()).or_default() += 1;
            }
        }

        let mut groups: Vec<GroupView> = Vec::new();
        let add_no_game = |groups: &mut Vec<GroupView>, count: usize, key: Option<&str>| {
            if let Some(group) = groups
                .iter_mut()
                .find(|group| group.kind == GroupKind::NoGame)
            {
                group.total_count += count;
                group.local_keys.extend(key.map(str::to_owned));
                return;
            }
            groups.push(GroupView {
                key: NO_GAME_GROUP_KEY.into(),
                label: t("No game").to_string(),
                kind: GroupKind::NoGame,
                icon_url: None,
                local_keys: key.map(str::to_owned).into_iter().collect(),
                name_key: None,
                total_count: count,
            });
        };
        let snapshot_groups = self
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.groups.as_slice())
            .unwrap_or_default();
        for group in snapshot_groups {
            let count = group
                .total_count
                .saturating_sub(collapsed.get(group.key.as_str()).copied().unwrap_or(0));
            if count == 0 {
                continue;
            }
            if group.kind == "desktop" {
                add_no_game(&mut groups, count, Some(&group.key));
                continue;
            }
            // `enrichLibraryGroup`: prefer the server's identity for the
            // label while the folder key keeps filtering the snapshot.
            let game = self.confident_game(&group.label);
            let label = game
                .map(|game| game.name.clone())
                .unwrap_or_else(|| group.label.clone());
            let icon_url = game
                .and_then(|game| game.icon_url.clone().or(game.logo_url.clone()))
                .or_else(|| group.icon_url.clone());
            let name_key = game_name_key(&label);
            match groups
                .iter_mut()
                .find(|known| known.name_key.as_deref() == Some(name_key.as_str()))
            {
                Some(known) => {
                    known.local_keys.push(group.key.clone());
                    known.total_count += count;
                    if known.icon_url.is_none() {
                        known.icon_url = icon_url;
                    }
                }
                None => groups.push(GroupView {
                    key: name_key.clone(),
                    label,
                    kind: GroupKind::Game,
                    icon_url,
                    local_keys: vec![group.key.clone()],
                    name_key: Some(name_key),
                    total_count: count,
                }),
            }
        }
        for row in uploaded {
            let Some(name) = row.game_name() else {
                add_no_game(&mut groups, 1, None);
                continue;
            };
            let name_key = game_name_key(name);
            let icon_url = row
                .game_ref
                .as_ref()
                .and_then(|game| game.icon_url.clone().or(game.logo_url.clone()));
            match groups
                .iter_mut()
                .find(|known| known.name_key.as_deref() == Some(name_key.as_str()))
            {
                Some(known) => {
                    known.total_count += 1;
                    if known.icon_url.is_none() {
                        known.icon_url = icon_url;
                    }
                }
                None => groups.push(GroupView {
                    key: name_key.clone(),
                    label: name.to_owned(),
                    kind: GroupKind::Game,
                    icon_url,
                    local_keys: Vec::new(),
                    name_key: Some(name_key),
                    total_count: 1,
                }),
            }
        }
        // The no-game chip sinks to the end; the rest rank by volume.
        groups.sort_by_key(|group| {
            (
                group.kind == GroupKind::NoGame,
                std::cmp::Reverse(group.total_count),
            )
        });
        groups
    }

    /// The grid's entries for the filters (`buildLibraryEntries`): local
    /// captures not yet linked to a loaded upload, and the uploads with
    /// their linked captures, merged in listing order.
    pub fn entries(
        &self,
        filters: LibraryFilters,
        active: Option<&GroupView>,
        query: &str,
    ) -> Vec<LibraryEntry> {
        let uploaded = self.uploaded_rows(filters.sort);
        let complete = self.uploads_complete(filters.sort);
        let items = self
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.items.as_slice())
            .unwrap_or_default();
        let cloud_ids: HashSet<&str> = uploaded.iter().map(|row| row.id.as_str()).collect();
        let linked_to_loaded = |item: &LibraryItem| {
            item.uploaded_clip_id
                .as_deref()
                .is_some_and(|id| cloud_ids.contains(id))
        };
        let mut local_by_clip: HashMap<&str, Vec<LibraryItem>> = HashMap::new();
        for item in items.iter().filter(|item| linked_to_loaded(item)) {
            if let Some(id) = item.uploaded_clip_id.as_deref() {
                local_by_clip.entry(id).or_default().push(item.clone());
            }
        }
        for linked in local_by_clip.values_mut() {
            linked.sort_by(compare_newest_first);
        }
        let query = query.trim().to_lowercase();
        let mut entries: Vec<LibraryEntry> = Vec::new();
        if filters.source != LibrarySource::Server {
            // Local captures call videos "replay" and images "screenshot".
            let kind = match filters.media {
                MediaFilter::Video => Some(CaptureKind::Replay),
                MediaFilter::Image => Some(CaptureKind::Screenshot),
                MediaFilter::All => None,
            };
            let local_keys: Option<HashSet<&str>> =
                active.map(|group| group.local_keys.iter().map(String::as_str).collect());
            entries.extend(
                items
                    .iter()
                    .filter(|item| !linked_to_loaded(item))
                    .filter(|item| placed_by_loaded_uploads(item, uploaded, complete, filters.sort))
                    .filter(|item| {
                        local_keys
                            .as_ref()
                            .is_none_or(|keys| keys.contains(item.group_key.as_str()))
                    })
                    .filter(|item| kind.is_none_or(|kind| item.kind == kind))
                    .filter(|item| {
                        query.is_empty()
                            || [
                                item.title.as_str(),
                                item.group_label.as_str(),
                                item.file_name.as_str(),
                            ]
                            .join(" ")
                            .to_lowercase()
                            .contains(&query)
                    })
                    .map(|item| LibraryEntry::Local {
                        item: self.enrich(item),
                    }),
            );
        }
        entries.extend(
            uploaded
                .iter()
                .filter(|row| match filters.media {
                    MediaFilter::All => true,
                    MediaFilter::Video => row.media_kind == MediaKind::Video,
                    MediaFilter::Image => row.media_kind == MediaKind::Image,
                })
                .filter(|row| {
                    active.is_none_or(|group| match group.kind {
                        GroupKind::NoGame => row.game_name().is_none(),
                        GroupKind::Game => {
                            group.name_key.as_deref()
                                == Some(game_name_key(row.game_name().unwrap_or("")).as_str())
                        }
                    })
                })
                .filter(|row| {
                    query.is_empty()
                        || [
                            row.title.as_str(),
                            row.game_name().unwrap_or(""),
                            row.description.as_deref().unwrap_or(""),
                        ]
                        .join(" ")
                        .to_lowercase()
                        .contains(&query)
                })
                .filter(|row| {
                    filters.source != LibrarySource::Local
                        || local_by_clip.contains_key(row.id.as_str())
                })
                .map(|row| LibraryEntry::Cloud {
                    row: row.clone(),
                    local_items: local_by_clip
                        .get(row.id.as_str())
                        .cloned()
                        .unwrap_or_default(),
                }),
        );
        let direction = filters.sort.direction();
        entries.sort_by_key(|entry| entry.listed_at() * direction);
        entries
    }

    /// Where the editor showing `current` sits in the grid's list, loading
    /// more uploads when it is the last one loaded or not loaded yet.
    pub fn navigation(&mut self, current: &Current, cx: &mut Context<Self>) -> Navigation {
        let filters = self.filters;
        self.uploaded(filters.sort, cx);
        let entries = self.entries(filters, None, "");
        let index = entries.iter().position(|entry| entry.matches(current));
        let direct = match current {
            Current::Local(id) => self.capture(id).cloned(),
            Current::Cloud(_) => None,
        };
        let uploaded = self.uploaded_rows(filters.sort);
        let complete = self.uploads_complete(filters.sort);
        let loaded = match current {
            Current::Cloud(id) => uploaded.iter().any(|row| row.id == *id),
            Current::Local(_) => direct.as_ref().is_some_and(|item| {
                placed_by_loaded_uploads(item, uploaded, complete, filters.sort)
            }),
        };
        let paging = self.paging(filters.sort);
        let needs_next = paging.has_next
            && !paging.fetching
            && !paging.error
            && match index {
                None => !loaded,
                Some(index) => index + 1 == entries.len(),
            };
        if needs_next {
            self.fetch_next_page(filters.sort, false, cx);
        }

        let linked_cloud = direct.as_ref().and_then(|item| {
            let clip_id = item.uploaded_clip_id.as_deref()?;
            entries
                .iter()
                .find(|entry| matches!(entry, LibraryEntry::Cloud { row, .. } if row.id == clip_id))
                .cloned()
        });
        let current_entry = match (current, linked_cloud, &direct) {
            (Current::Local(_), Some(cloud), _) => Some(cloud),
            (Current::Local(_), None, Some(item)) => Some(LibraryEntry::Local {
                item: self.enrich(item),
            }),
            _ => index.map(|index| entries[index].clone()),
        };
        let local_item = match current {
            Current::Local(_) => direct,
            Current::Cloud(id) => current_entry
                .as_ref()
                .and_then(LibraryEntry::local_item)
                .cloned()
                .or_else(|| self.linked_items(id).into_iter().next()),
        };
        Navigation {
            prev: index
                .filter(|index| *index > 0)
                .map(|index| entries[index - 1].clone()),
            next: index.and_then(|index| entries.get(index + 1).cloned()),
            current: current_entry,
            local_item,
        }
    }

    pub fn capture(&self, id: &str) -> Option<&LibraryItem> {
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.items.iter().find(|item| item.id == id))
    }

    /// Every capture linked to the clip, newest first (`useLocalClipPlayback`).
    pub fn linked_items(&self, clip_id: &str) -> Vec<LibraryItem> {
        let mut items: Vec<LibraryItem> = self
            .snapshot
            .as_ref()
            .map(|snapshot| {
                snapshot
                    .items
                    .iter()
                    .filter(|item| item.uploaded_clip_id.as_deref() == Some(clip_id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        items.sort_by(compare_newest_first);
        items
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Paging {
    pub has_next: bool,
    pub fetching: bool,
    pub error: bool,
}

/// Sentinel key for captures and server rows that carry no game.
const NO_GAME_GROUP_KEY: &str = "::no-game";

pub fn game_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn date_ms(value: &str) -> i64 {
    format::parse_date(value)
        .map(|date| (date.unix_timestamp_nanos() / 1_000_000) as i64)
        .unwrap_or(0)
}

/// The server's listing time, so merged entries keep its page order.
fn clip_listed_at(row: &Clip) -> &str {
    row.posted_at()
}

/// Most recently modified first; ids break ties so the order is stable.
fn compare_newest_first(a: &LibraryItem, b: &LibraryItem) -> std::cmp::Ordering {
    date_ms(&b.modified_at)
        .cmp(&date_ms(&a.modified_at))
        .then_with(|| a.id.cmp(&b.id))
}

/// Whether the upload pages loaded so far place a capture
/// (`isPlacedByLoadedUploads`). Until every page is in, a capture past the
/// last loaded clip could belong after clips not fetched yet.
fn placed_by_loaded_uploads(
    item: &LibraryItem,
    uploaded: &[Clip],
    complete: bool,
    sort: LibrarySort,
) -> bool {
    let Some(last) = uploaded.last().filter(|_| !complete) else {
        return true;
    };
    if let Some(id) = &item.uploaded_clip_id {
        return uploaded.iter().any(|row| row.id == *id);
    }
    (date_ms(&item.created_at) - date_ms(clip_listed_at(last))) * sort.direction() <= 0
}

/// How visible a published clip is, as the privacy picker shows it.
pub fn privacy_badge(privacy: Option<Privacy>) -> (&'static str, SharedString) {
    privacy.map_or(("monitor", t("Local")), privacy_option)
}

/// A slack between a recorded range and a probed duration: exports are
/// exact cuts, so the two differ by at most a frame or an audio packet.
const RANGE_TOLERANCE_MS: u64 = 100;

/// A window of a local file, in its own timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaWindow {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The linked local file range that holds the clip's uncut server source, so
/// the editor's time zero is the source's (`localClipSource`).
pub fn local_clip_source(items: &[LibraryItem], clip: &Clip) -> Option<(LibraryItem, MediaWindow)> {
    let linked: Vec<&LibraryItem> = items
        .iter()
        .filter(|item| item.uploaded_clip_id.as_deref() == Some(clip.id.as_str()))
        .collect();
    for item in &linked {
        if let Some(window) = recording_source_window(item, clip) {
            return Some(((*item).clone(), window));
        }
    }
    if clip.trim_start_ms.is_some() || clip.trim_end_ms.is_some() {
        return None;
    }
    for item in &linked {
        let current_download = item.uploaded_clip_media_version.is_some()
            && item.uploaded_clip_media_version == clip.source_version;
        if !current_download {
            continue;
        }
        let length = positive(clip.source_duration_ms).or(positive(item.duration_ms));
        if let Some(window) = fit_window(0, length, item.duration_ms) {
            return Some(((*item).clone(), window));
        }
    }
    None
}

fn recording_source_window(item: &LibraryItem, clip: &Clip) -> Option<MediaWindow> {
    let start = item.uploaded_clip_source_start_ms?;
    let uploaded = positive(item.uploaded_clip_source_duration_ms)?;
    let source = positive(clip.source_duration_ms).unwrap_or(uploaded);
    if source.abs_diff(uploaded) > RANGE_TOLERANCE_MS {
        return None;
    }
    fit_window(start, Some(source), item.duration_ms)
}

/// The window of `length` at `start`, when the file is long enough.
fn fit_window(start: u64, length: Option<u64>, file_ms: Option<u64>) -> Option<MediaWindow> {
    let length = length?;
    let file_ms = positive(file_ms)?;
    if start >= file_ms {
        return None;
    }
    let end = (start + length).min(file_ms);
    if end - start + RANGE_TOLERANCE_MS < length {
        return None;
    }
    Some(MediaWindow {
        start_ms: start,
        end_ms: end,
    })
}

fn positive(value: Option<u64>) -> Option<u64> {
    value.filter(|value| *value > 0)
}

/// A cache-busted URL for local media that may be replaced in place
/// (`versionedLocalMediaUrl`).
pub fn versioned_media_url(item: &LibraryItem) -> String {
    match url::Url::parse(&item.media_url) {
        Ok(mut url) => {
            url.query_pairs_mut()
                .append_pair("v", &format!("{}-{}", item.modified_at, item.size_bytes));
            url.to_string()
        }
        Err(_) => item.media_url.clone(),
    }
}

/// A bridge payload the runtime accepts as its first argument.
pub fn arg(value: impl serde::Serialize) -> Vec<Value> {
    vec![serde_json::to_value(value).unwrap_or(Value::Null)]
}
