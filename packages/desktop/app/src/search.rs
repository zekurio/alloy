//! The header's search results (`SearchResultsPopover`): games, users, and
//! clips matching the query, then local captures from the desktop library,
//! searched as the user types. The header hosts it and forwards the arrow
//! keys, Enter, and Escape from its field.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Deserialize;

use crate::api::{Clip, Game, MediaFilter, SearchResults, ThumbWidth, UserListRow};
use crate::app::AppState;
use crate::components::browse::user_display_name;
use crate::components::media::{media_placeholder, skeleton};
use crate::desktop::Desktop;
use crate::format;
use crate::i18n::{t, tf, tp};
use crate::pages::ClipsRevision;
use crate::router::{ProfileTab, Route};
use crate::runtime;
use crate::shell::navigate;
use crate::theme::{ActivePalette, Appearance};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{RADIUS_MD, RADIUS_SM, TextScale, avatar, icon_sized};

/// `SEARCH_DEBOUNCE_MS`.
const DEBOUNCE: Duration = Duration::from_millis(180);
/// Results per section, server and local alike.
const LIMIT: u32 = 8;

/// Asks the header to close the popover and clear its field, after a result
/// was picked.
pub struct Dismiss;

/// The header search box's text, which the library also filters by
/// (`useAppSearchStore`).
#[derive(Default)]
pub struct SearchQuery(pub String);

impl Global for SearchQuery {}

impl EventEmitter<Dismiss> for SearchPopover {}

/// A capture from the desktop library, with what the search reads.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalCapture {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    filename: String,
    #[serde(default)]
    file_name: String,
    thumbnail_url: Option<String>,
    thumb_blur_hash: Option<String>,
    #[serde(default)]
    source: String,
    #[serde(default)]
    group_label: String,
    game_name: Option<String>,
    game_icon_url: Option<String>,
    duration_ms: Option<u64>,
    description: Option<String>,
    tags: Option<String>,
    #[serde(default)]
    mentions: Vec<LocalMention>,
    uploaded_clip_id: Option<String>,
    #[serde(default)]
    created_at: String,
}

#[derive(Clone, Deserialize)]
struct LocalMention {
    username: String,
}

#[derive(Deserialize)]
struct LocalSnapshot {
    items: Vec<LocalCapture>,
}

impl LocalCapture {
    /// `displayGameName` without the server's game lookup: the recorded
    /// game, else the group for game captures.
    fn game_label(&self) -> &str {
        match &self.game_name {
            Some(name) => name,
            None if self.source == "display" => "",
            None => &self.group_label,
        }
    }

    /// `localClipScore`: 0 for a title prefix, 1 inside the title, 2 for the
    /// game, 3 for the file, description, tags, or mentions.
    fn score(&self, needle: &str) -> Option<u8> {
        let title = self.title.trim().to_lowercase();
        if title.starts_with(needle) {
            return Some(0);
        }
        if title.contains(needle) {
            return Some(1);
        }
        let game = [
            self.game_label(),
            self.game_name.as_deref().unwrap_or(""),
            &self.group_label,
        ];
        if joined(&game).contains(needle) {
            return Some(2);
        }
        let mut rest = vec![
            self.file_name.as_str(),
            self.filename.as_str(),
            self.description.as_deref().unwrap_or(""),
            self.tags.as_deref().unwrap_or(""),
        ];
        rest.extend(
            self.mentions
                .iter()
                .map(|mention| mention.username.as_str()),
        );
        joined(&rest).contains(needle).then_some(3)
    }
}

/// `normalizeSearchText` over a list.
fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim().to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

/// `searchLocalClips`: the best matches, newest first within a score.
fn search_local(items: &[LocalCapture], query: &str) -> Vec<LocalCapture> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<(u8, i64, &LocalCapture)> = items
        .iter()
        .filter_map(|item| {
            let created = format::parse_date(&item.created_at)
                .map(|date| date.unix_timestamp())
                .unwrap_or(0);
            item.score(&needle).map(|score| (score, created, item))
        })
        .collect();
    matches.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    matches
        .into_iter()
        .take(LIMIT as usize)
        .map(|(_, _, item)| item.clone())
        .collect()
}

/// One row of the results, in keyboard order.
enum Item {
    Game(Game),
    User(UserListRow),
    /// A server clip, with the local capture it was uploaded from.
    Clip(Box<Clip>, Option<LocalCapture>),
    Local(LocalCapture),
}

pub struct SearchPopover {
    /// The field's text, trimmed.
    query: String,
    /// `query` once it held still for the debounce.
    settled: String,
    /// The last results, kept while the next query loads
    /// (`keepPreviousData`).
    results: Option<SearchResults>,
    fetching: bool,
    error: Option<String>,
    query_generation: u64,
    fetch_generation: u64,
    library: Option<Vec<LocalCapture>>,
    library_revision: Option<u64>,
    library_loading: bool,
    local: Vec<LocalCapture>,
    items: Vec<Item>,
    active: usize,
    scroll: ScrollHandle,
}

impl SearchPopover {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Uploads and edits elsewhere refetch the results on screen
        // (`invalidateClipCaches` covers search).
        cx.observe_global::<ClipsRevision>(|this, cx| {
            if !this.settled.is_empty() {
                this.search_server(cx);
            }
        })
        .detach();
        Self {
            query: String::new(),
            settled: String::new(),
            results: None,
            fetching: false,
            error: None,
            query_generation: 0,
            fetch_generation: 0,
            library: None,
            library_revision: None,
            library_loading: false,
            local: Vec::new(),
            items: Vec::new(),
            active: 0,
            scroll: ScrollHandle::new(),
        }
    }

    /// Takes the field's new text and searches once it holds still.
    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query.trim().to_owned();
        self.query_generation += 1;
        let generation = self.query_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.query_generation == generation {
                    this.settle(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settled = self.query.clone();
        if self.settled.is_empty() {
            cx.notify();
            return;
        }
        self.search_server(cx);
        self.search_library(cx);
        cx.notify();
    }

    fn search_server(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.fetch_generation += 1;
        let generation = self.fetch_generation;
        self.fetching = true;
        let query = self.settled.clone();
        let task = runtime::io(async move { api.search(&query, LIMIT).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.fetch_generation != generation {
                    return;
                }
                this.fetching = false;
                match result {
                    Ok(results) => {
                        this.results = Some(results);
                        this.error = None;
                    }
                    Err(error) => {
                        this.results = None;
                        this.error = Some(error.to_string());
                    }
                }
                this.rebuild();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Matches local captures, loading the library first when it changed.
    fn search_library(&mut self, cx: &mut Context<Self>) {
        let revision = cx
            .try_global::<Desktop>()
            .map(|desktop| desktop.library_revision);
        if Desktop::runtime(cx).is_some()
            && self.library_revision != revision
            && !self.library_loading
        {
            self.library_loading = true;
            let task = Desktop::invoke("recording.getLibrary", Vec::new(), cx);
            cx.spawn(async move |this, cx| {
                let snapshot = task.await.and_then(|value| {
                    serde_json::from_value::<LocalSnapshot>(value).map_err(Into::into)
                });
                this.update(cx, |this, cx| {
                    this.library_loading = false;
                    this.library_revision = revision;
                    match snapshot {
                        Ok(snapshot) => this.library = Some(snapshot.items),
                        Err(error) => log::warn!("Couldn't read the capture library: {error:#}"),
                    }
                    this.local =
                        search_local(this.library.as_deref().unwrap_or(&[]), &this.settled);
                    this.rebuild();
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        self.local = search_local(self.library.as_deref().unwrap_or(&[]), &self.settled);
        self.rebuild();
    }

    /// Flattens the results in keyboard order, and puts the highlight back
    /// on the first row.
    fn rebuild(&mut self) {
        let results = self.results.clone().unwrap_or_default();
        let library = self.library.as_deref().unwrap_or(&[]);
        let local_for = |clip: &Clip| {
            library
                .iter()
                .find(|item| item.uploaded_clip_id.as_deref() == Some(clip.id.as_str()))
                .cloned()
        };
        let mut items: Vec<Item> = Vec::new();
        items.extend(results.games.into_iter().map(Item::Game));
        items.extend(results.users.into_iter().map(Item::User));
        let server_ids: Vec<String> = results.clips.iter().map(|clip| clip.id.clone()).collect();
        items.extend(results.clips.into_iter().map(|clip| {
            let local = local_for(&clip);
            Item::Clip(Box::new(clip), local)
        }));
        items.extend(
            self.local
                .iter()
                .filter(|item| {
                    item.uploaded_clip_id
                        .as_ref()
                        .is_none_or(|id| !server_ids.contains(id))
                })
                .cloned()
                .map(Item::Local),
        );
        self.items = items;
        self.active = 0;
    }

    /// Whether a search is under way: the debounce, the request, or the
    /// first read of the library.
    fn pending(&self, cx: &App) -> bool {
        self.fetching
            || self.query != self.settled
            || (Desktop::runtime(cx).is_some() && self.library.is_none() && self.library_loading)
    }

    /// Moves the highlight by `step`, wrapping; false when there is nothing
    /// to highlight.
    pub fn move_active(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let len = self.items.len() as isize;
        self.active = (self.active as isize + step).rem_euclid(len) as usize;
        cx.notify();
        true
    }

    /// Opens the highlighted result; false when there is none.
    pub fn commit_active(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.items.is_empty() {
            return false;
        }
        self.commit(self.active, window, cx);
        true
    }

    /// Closes the popover, clears the field, then opens the result.
    fn commit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        cx.emit(Dismiss);
        match item {
            Item::Game(game) => navigate(
                Route::Game {
                    slug: game.slug.clone(),
                    media: MediaFilter::Video,
                },
                window,
                cx,
            ),
            Item::User(user) => navigate(
                Route::Profile {
                    username: user.username.clone(),
                    tab: ProfileTab::Clips,
                },
                window,
                cx,
            ),
            Item::Clip(clip, _) => crate::viewer::open(
                clip.as_ref().clone(),
                vec![clip.as_ref().clone()],
                window,
                cx,
            ),
            Item::Local(capture) => navigate(
                Route::LibraryCapture {
                    id: capture.id.clone(),
                },
                window,
                cx,
            ),
        }
    }

    /// `RowButton`: highlighted while active or hovered; hovering moves the
    /// highlight.
    fn row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let hover = p.accent_soft;
        div()
            .id(("search-result", index))
            .flex()
            .w_full()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .cursor_pointer()
            .when(self.active == index, |this| this.bg(p.accent_soft))
            .hover(move |style| style.bg(hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.active != index {
                    this.active = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.commit(index, window, cx)))
    }

    /// `SearchItemText`'s title.
    fn title(&self, index: usize, text: impl Into<SharedString>, cx: &App) -> Div {
        let p = cx.palette();
        div()
            .truncate()
            .fs_sm()
            .medium()
            .text_color(if self.active == index {
                p.accent
            } else {
                p.foreground
            })
            .child(text.into())
    }

    fn render_item(&self, index: usize, item: &Item, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let api = AppState::api(cx);
        let resolve =
            |path: Option<&str>| path.and_then(|path| api.as_ref().map(|api| api.resolve(path)));
        let meta = || {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .fs_xs()
                .semibold()
                .text_color(p.foreground_muted)
        };
        match item {
            // `GameRowItem`.
            Item::Game(game) => {
                let icon_url = resolve(game.icon_url.as_deref().or(game.logo_url.as_deref()));
                self.row(index, cx)
                    .child(game_icon(icon_url.as_deref(), 36., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.title(index, game.name.clone(), cx))
                            .child(meta().truncate().child(count_label(
                                game.clip_count,
                                "clip",
                                "clips",
                            ))),
                    )
                    .into_any_element()
            }
            // `UserRowItem`.
            Item::User(user) => {
                let image = resolve(user.image.as_deref());
                self.row(index, cx)
                    .child(avatar(&user.id, image.as_deref(), 36., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.title(
                                index,
                                user_display_name(user.display_name.as_deref(), &user.username),
                                cx,
                            ))
                            .child(meta().child(user.username.clone()).child(count_label(
                                user.clip_count,
                                "clip",
                                "clips",
                            ))),
                    )
                    .into_any_element()
            }
            // `ClipRowItem`.
            Item::Clip(clip, local) => {
                let thumb = clip
                    .thumb_key
                    .as_ref()
                    .and(api.as_ref())
                    .map(|api| api.clip_thumbnail_url(clip, ThumbWidth::W320));
                let fallback = local.as_ref().and_then(|local| local.thumbnail_url.clone());
                let blurhash = clip.thumb_blur_hash.clone().or_else(|| {
                    local
                        .as_ref()
                        .and_then(|local| local.thumb_blur_hash.clone())
                });
                let seed = clip.game_id.clone().unwrap_or_else(|| clip.id.clone());
                let label: SharedString = clip
                    .game_name()
                    .map(|name| SharedString::from(name.to_owned()))
                    .unwrap_or_else(|| t("Uncategorised"));
                let game_icon_url = resolve(
                    clip.game_ref
                        .as_ref()
                        .and_then(|game| game.icon_url.as_deref().or(game.logo_url.as_deref())),
                );
                let author_image = resolve(clip.author_image.as_deref());
                self.row(index, cx)
                    .child(media_thumb(
                        &seed,
                        blurhash.as_deref(),
                        thumb.or(fallback).as_deref(),
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.title(index, clip.title.clone(), cx))
                            .child(
                                meta()
                                    .child(
                                        div()
                                            .flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(game_icon(game_icon_url.as_deref(), 14., cx))
                                            .child(div().truncate().child(label)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(avatar(
                                                &clip.author_id,
                                                author_image.as_deref(),
                                                14.,
                                                cx,
                                            ))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .child(clip.author_username.clone()),
                                            ),
                                    )
                                    .child(div().flex_none().child(count_label(
                                        clip.view_count,
                                        "view",
                                        "views",
                                    ))),
                            ),
                    )
                    .into_any_element()
            }
            // `LocalClipRowItem`.
            Item::Local(capture) => {
                let label: SharedString = match capture.game_label() {
                    "" if capture.group_label.is_empty() => t("Local capture"),
                    "" => capture.group_label.clone().into(),
                    name => name.to_owned().into(),
                };
                let seed = [
                    capture.game_label(),
                    capture.group_label.as_str(),
                    &capture.id,
                ]
                .into_iter()
                .find(|seed| !seed.is_empty())
                .unwrap_or_default()
                .to_owned();
                let mut details = Vec::new();
                if let Some(duration) = capture.duration_ms.filter(|ms| *ms > 0) {
                    details.push(format::duration_ms(duration));
                }
                let relative = format::relative_time(&capture.created_at);
                if !relative.is_empty() {
                    details.push(relative);
                }
                self.row(index, cx)
                    .child(media_thumb(
                        &seed,
                        capture.thumb_blur_hash.as_deref(),
                        capture.thumbnail_url.as_deref(),
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.title(index, capture.title.clone(), cx))
                            .child(
                                meta()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(game_icon(
                                                capture.game_icon_url.as_deref(),
                                                14.,
                                                cx,
                                            ))
                                            .child(div().truncate().child(label)),
                                    )
                                    .children(
                                        details
                                            .into_iter()
                                            .map(|detail| div().flex_none().child(detail)),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    /// `SearchResultsBody` with results: the games, users, and clips
    /// sections.
    fn render_results(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut games = Vec::new();
        let mut users = Vec::new();
        let mut clips = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let row = self.render_item(index, item, cx);
            match item {
                Item::Game(_) => games.push(row),
                Item::User(_) => users.push(row),
                Item::Clip(..) | Item::Local(_) => clips.push(row),
            }
        }
        let sections = [
            ("gamepad", t("Games"), games),
            ("user", t("Users"), users),
            ("film", t("Clips"), clips),
        ];
        div()
            .id("search-results-list")
            .flex()
            .flex_col()
            .max_h(window.viewport_size().height * 0.7)
            .overflow_y_scroll()
            .smooth_scroll(&self.scroll)
            .pt(px(2.))
            .children(
                sections
                    .into_iter()
                    .filter(|(_, _, rows)| !rows.is_empty())
                    .map(|(icon_name, label, rows)| {
                        div()
                            .flex()
                            .flex_col()
                            .child(group_label(icon_name, label, cx))
                            .children(rows)
                    }),
            )
            .into_any_element()
    }
}

/// `GroupLabel`: a section's uppercase heading.
fn group_label(icon_name: &str, label: SharedString, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .pt(px(8.))
        .pb(px(4.))
        .fs_xs()
        .semibold()
        .text_color(p.foreground_muted)
        .child(icon_sized(icon_name, 12., p.foreground_muted))
        .child(label.to_uppercase())
}

/// "3 clips", "1 view".
fn count_label(count: u64, one: &str, other: &str) -> String {
    format!("{} {}", format::count(count), tp(count, one, other, &[]))
}

/// `GameIcon`: the game's art, contained, else the faint gamepad at most
/// 32 px.
fn game_icon(url: Option<&str>, size: f32, cx: &mut App) -> Div {
    let color = cx.palette().foreground_faint;
    let loaded = url.and_then(|url| crate::images::remote(url, cx));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(RADIUS_SM))
        .overflow_hidden()
        .map(|this| match loaded {
            Some(image) => this.child(img(image).size_full().object_fit(ObjectFit::Contain)),
            None => this.child(icon_sized("gamepad-2", size.min(32.), color)),
        })
}

/// `SearchMediaThumb`: a 64 px 16:9 still over its placeholder.
fn media_thumb(seed: &str, blurhash: Option<&str>, url: Option<&str>, cx: &mut App) -> Div {
    let p = cx.palette().clone();
    let loaded = url.and_then(|url| crate::images::remote(url, cx));
    div()
        .relative()
        .flex_none()
        .w(px(64.))
        .h(px(36.))
        .rounded(px(RADIUS_SM))
        .overflow_hidden()
        .bg(p.surface_sunken)
        .child(media_placeholder(seed, blurhash, RADIUS_SM, cx))
        .when_some(loaded, |this, image| {
            this.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
        })
}

/// `EmptyBlock`: why there is nothing to show.
fn empty_block(title: SharedString, hint: SharedString, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .px(px(12.))
        .py(px(16.))
        .child(
            div()
                .mt(px(2.))
                .child(icon_sized("search", 16., p.foreground_muted)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .fs_sm()
                        .semibold()
                        .text_color(p.foreground)
                        .child(title),
                )
                .child(
                    div()
                        .fs_xs()
                        .semibold()
                        .text_color(p.foreground_muted)
                        .child(hint),
                ),
        )
}

/// `SearchResultsSkeleton`: placeholder rows for a query's first paint.
fn results_skeleton(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .py(px(4.))
        .children((0..5usize).map(|row| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .py(px(8.))
                .child(skeleton(
                    ("search-skeleton-thumb", row),
                    px(64.),
                    36.,
                    RADIUS_SM,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(skeleton(
                            ("search-skeleton-title", row),
                            relative(0.4),
                            14.,
                            RADIUS_MD,
                            cx,
                        ))
                        .child(skeleton(
                            ("search-skeleton-meta", row),
                            relative(0.6),
                            12.,
                            RADIUS_MD,
                            cx,
                        )),
                )
        }))
}

/// `SearchLoadingBar`: a thin accent sweep along the top edge while a search
/// is in flight.
fn loading_bar(cx: &App) -> impl IntoElement {
    let accent = cx.palette().accent;
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(2.))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.25))
                .rounded_full()
                .bg(accent)
                .with_animation(
                    "search-loading",
                    Animation::new(Duration::from_millis(1050))
                        .repeat()
                        .with_easing(ease_out_quint()),
                    // `translateX(-120%)` to `translateX(420%)` of a quarter
                    // width.
                    |this, delta| this.left(relative(-0.3 + 1.35 * delta)),
                ),
        )
}

impl Render for SearchPopover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let pending = self.pending(cx);
        let body = if !self.items.is_empty() {
            self.render_results(window, cx)
        } else if pending {
            results_skeleton(cx).into_any_element()
        } else if let Some(error) = &self.error {
            let hint = if error.trim().is_empty() {
                t("Search failed")
            } else {
                error.clone().into()
            };
            empty_block(t("Couldn't search"), hint, cx).into_any_element()
        } else {
            empty_block(
                t("No matches"),
                tf(
                    "Nothing found for {query}. Try a different title, game, file, or user.",
                    &[("query", &format!("\"{}\"", self.settled))],
                ),
                cx,
            )
            .into_any_element()
        };
        let shadow = match p.appearance {
            Appearance::Dark => black().opacity(0.78),
            Appearance::Light => black().opacity(0.14),
        };
        div()
            .id("search-popover")
            .occlude()
            .relative()
            .w_full()
            .overflow_hidden()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border_strong)
            .bg(p.surface_raised)
            .shadow(vec![BoxShadow {
                color: shadow,
                offset: point(px(0.), px(24.)),
                blur_radius: px(60.),
                spread_radius: px(-28.),
                inset: false,
            }])
            .child(body)
            .when(pending, |this| this.child(loading_bar(cx)))
    }
}
