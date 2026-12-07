//! Settings › Administration › Games (`AdminGamesCard`): the searchable game
//! cards, the create, edit and delete dialogs (`admin-game-dialogs.tsx`), and
//! the artwork editor (`GameArtworkEditor`) with its SteamGridDB options
//! (`SteamGridDBArtworkGrid`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value};
use time::format_description::well_known::Iso8601;
use time::{OffsetDateTime, UtcOffset};

use super::{SEARCH_WIDTH, error_text};
use crate::api::Game;
use crate::api::admin::{GameAssetRole, NewGame, SteamGridAsset};
use crate::app::AppState;
use crate::components::date_picker::{self, DatePicker};
use crate::i18n::{t, tf, tp};
use crate::settings::panel::{card, list_empty, loading, measure};
use crate::theme::ActivePalette;
use crate::ui::controls::{Tone, callout, field};
use crate::ui::dialog::{self, ModalView};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_MD, TextScale, icon_sized};
use crate::{images, runtime};

/// `GAME_ASSET_ROLES`: the editor's order, cover first.
const ROLES: [GameAssetRole; 4] = [
    GameAssetRole::Grid,
    GameAssetRole::Hero,
    GameAssetRole::Logo,
    GameAssetRole::Icon,
];

/// The dialog's content width: 640px less its 24px gutters.
const EDITOR_WIDTH: f32 = 592.;

pub struct AdminGamesPanel {
    games: Option<Result<Vec<Game>, String>>,
    search: Entity<InputState>,
    width: f32,
    _subscription: Subscription,
}

impl AdminGamesPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search games")));
        let subscription = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        if let Some(api) = AppState::api(cx) {
            let task = runtime::io(async move { api.admin_games().await });
            cx.spawn(async move |this, cx| {
                let result = task
                    .await
                    .map_err(|error| error_text(&error, "Couldn't load games"));
                this.update(cx, |this, cx| {
                    this.games = Some(result);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        Self {
            games: None,
            search,
            width: 0.,
            _subscription: subscription,
        }
    }

    /// `setAdminGameCacheRow`: replaces the game's card, or puts a new one
    /// first.
    fn upsert(&mut self, game: Game, cx: &mut Context<Self>) {
        if let Some(Ok(games)) = &mut self.games {
            match games.iter_mut().find(|row| row.id == game.id) {
                Some(row) => *row = game,
                None => games.insert(0, game),
            }
        }
        crate::pages::invalidate_games(cx);
        cx.notify();
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(Ok(games)) = &mut self.games {
            games.retain(|game| game.id != id);
        }
        crate::pages::invalidate_games(cx);
        cx.notify();
    }

    /// `AdminGameCard`.
    fn game_card(&self, index: usize, game: &Game, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let has_clips = game.clip_count > 0;
        let panel = cx.weak_entity();
        let edit_game = game.clone();
        let delete_game = game.clone();
        let delete_panel = panel.clone();
        let delete_tooltip = if has_clips {
            t("Only games without clips can be deleted.")
        } else {
            t("Delete game")
        };
        card(cx)
            .flex_row()
            .items_center()
            .gap_4()
            .p_4()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h_16()
                    .w_20()
                    .child(game_icon(
                        game.logo_url.as_deref().or(game.icon_url.as_deref()),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .fs_base()
                            .semibold()
                            .child(game.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .fs_sm()
                            .text_color(p.foreground_muted)
                            .child(game.slug.clone()),
                    )
                    .child(
                        div()
                            .mt_1()
                            .fs_xs()
                            .text_color(p.foreground_faint)
                            .child(format!(
                                "{} {}",
                                game.clip_count,
                                if game.clip_count == 1 {
                                    t("clip")
                                } else {
                                    t("clips")
                                }
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new(("game-edit", index))
                            .ghost()
                            .size(ButtonSize::Icon)
                            .icon("pencil")
                            .tooltip(t("Edit game"))
                            .on_click(move |_, window, cx| {
                                GameDialog::open(Some(edit_game.clone()), panel.clone(), window, cx)
                            }),
                    )
                    // A ghost icon button in the danger color.
                    .child(
                        div()
                            .id(("game-delete", index))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size_8()
                            .rounded(px(RADIUS_LG))
                            .child(icon_sized("trash", 14., p.danger))
                            .tooltip(move |window, cx| {
                                Tooltip::new(delete_tooltip.clone()).build(window, cx)
                            })
                            .map(|this| {
                                if has_clips {
                                    this.opacity(0.4)
                                } else {
                                    this.cursor_pointer().on_click(move |_, window, cx| {
                                        DeleteGameDialog::open(
                                            delete_game.clone(),
                                            delete_panel.clone(),
                                            window,
                                            cx,
                                        )
                                    })
                                }
                            }),
                    ),
            )
            .into_any_element()
    }
}

impl Render for AdminGamesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(games) = self.games.clone() else {
            return loading(cx).into_any_element();
        };
        let p = cx.palette().clone();
        let search = self.search.read(cx).value().trim().to_lowercase();
        let summary = match &games {
            Ok(games) if !games.is_empty() => {
                let count = games.len() as u64;
                Some(tp(count, "{count} game", "{count} games", &[]))
            }
            _ => None,
        };
        let list = match games {
            Err(error) => callout(Tone::Danger, None, error, cx).into_any_element(),
            Ok(games) if games.is_empty() => list_empty(t("No games yet"), cx).into_any_element(),
            Ok(games) => {
                let filtered: Vec<Game> = games
                    .into_iter()
                    .filter(|game| {
                        search.is_empty()
                            || game.name.to_lowercase().contains(&search)
                            || game.slug.to_lowercase().contains(&search)
                    })
                    .collect();
                if filtered.is_empty() {
                    list_empty(t("No games found"), cx).into_any_element()
                } else {
                    let gap = 12.;
                    let columns = (((self.width + gap) / (360. + gap)).floor() as usize).max(1);
                    let cards: Vec<AnyElement> = filtered
                        .iter()
                        .enumerate()
                        .map(|(index, game)| self.game_card(index, game, cx))
                        .collect();
                    let rows = cards.len().div_ceil(columns);
                    let mut cards = cards.into_iter();
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(measure(cx.weak_entity(), |this: &mut Self, width| {
                            let changed = (this.width - width).abs() > 0.5;
                            this.width = width;
                            changed
                        }))
                        .children((0..rows).map(|_| {
                            let row: Vec<AnyElement> = cards.by_ref().take(columns).collect();
                            let filler = columns - row.len();
                            div()
                                .flex()
                                .gap_3()
                                .children(
                                    row.into_iter()
                                        .map(|card| div().flex_1().min_w_0().child(card)),
                                )
                                .children((0..filler).map(|_| div().flex_1()))
                        }))
                        .into_any_element()
                }
            }
        };
        let panel = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .fs_sm()
                            .text_color(p.foreground_muted)
                            .children(summary),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(SEARCH_WIDTH)).child(
                                TextField::new(&self.search).prefix(icon_sized(
                                    "search",
                                    16.,
                                    p.foreground_muted,
                                )),
                            ))
                            .child(
                                Button::new("game-add")
                                    .secondary()
                                    .size(ButtonSize::Icon)
                                    .icon("plus")
                                    .icon_size(16.)
                                    .tooltip(t("Add game"))
                                    .on_click(move |_, window, cx| {
                                        GameDialog::open(None, panel.clone(), window, cx)
                                    }),
                            ),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}

/// `GameIcon`: the image contained in its box, or a faint gamepad when
/// there's none or it failed.
fn game_icon(url: Option<&str>, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let url = url.and_then(|url| Some(AppState::api(cx)?.resolve(url)));
    match url {
        Some(url) => match images::remote(&url, cx) {
            Some(image) => img(image)
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None if images::failed(&url, cx) => {
                icon_sized("gamepad-2", 32., p.foreground_faint).into_any_element()
            }
            None => div().into_any_element(),
        },
        None => icon_sized("gamepad-2", 32., p.foreground_faint).into_any_element(),
    }
}

/// The delete confirmation (`ConfirmDeleteDialog` with `DeleteGamePreview`).
struct DeleteGameDialog {
    game: Game,
    panel: WeakEntity<AdminGamesPanel>,
    pending: bool,
}

impl ModalView for DeleteGameDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl DeleteGameDialog {
    fn open(game: Game, panel: WeakEntity<AdminGamesPanel>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|_| Self {
            game,
            panel,
            pending: false,
        });
        dialog::open(view, window, cx);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.pending {
            return;
        }
        self.pending = true;
        cx.notify();
        let id = self.game.id.clone();
        let task = runtime::io({
            let id = id.clone();
            async move { api.delete_game(&id).await }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(()) => {
                        this.panel
                            .update(cx, |panel, cx| panel.remove(&id, cx))
                            .ok();
                        dialog::close(cx.entity_id(), window, cx);
                    }
                    Err(error) => toast::error(error_text(&error, "Couldn't delete game"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for DeleteGameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        let game = &self.game;
        let clip_count = tp(
            game.clip_count,
            "1 linked clip",
            "{count} linked clips",
            &[],
        );
        let icon_url = game
            .icon_url
            .as_deref()
            .or(game.logo_url.as_deref())
            .or(game.grid_url.as_deref());
        dialog::panel(384., cx)
            .rounded(px(12.))
            .border_color(p.border.opacity(0.8))
            .p_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().fs_base().medium().child(t("Delete this game?")))
                    .child(div().fs_sm().text_color(p.foreground_dim).child(t(
                        "The game and its artwork will be removed. This can't be undone.",
                    ))),
            )
            .child(
                card(cx).flex_col().gap_3().p_3().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size_10()
                                .rounded(px(RADIUS_MD))
                                .overflow_hidden()
                                .child(game_icon(icon_url, cx)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().fs_sm().semibold().child(game.name.clone()))
                                .child(
                                    div()
                                        .truncate()
                                        .fs_xs()
                                        .text_color(p.foreground_muted)
                                        .child(format!("{} · {}", game.slug, clip_count)),
                                ),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("game-delete-cancel")
                            .outline()
                            .label(t("Cancel"))
                            .disabled(self.pending)
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("game-delete-confirm")
                            .destructive()
                            .label(if self.pending {
                                t("Deleting")
                            } else {
                                t("Delete")
                            })
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}

/// `StagedArtwork`: an artwork change waiting for the dialog's save, so
/// cancelling discards every slot at once.
enum Staged {
    File {
        bytes: Vec<u8>,
        name: String,
        preview: Arc<Image>,
    },
    Url {
        url: String,
        preview: String,
    },
    Remove,
}

/// What a slot shows: a picked file, or an image on the server or
/// SteamGridDB.
enum Preview {
    Local(Arc<Image>),
    Remote(String),
}

/// One role's SteamGridDB options.
enum Artwork {
    Loading,
    Loaded(Vec<SteamGridAsset>),
    Failed { error: String, retrying: bool },
}

/// `CreateGameForm` without a game, `EditGameForm` with one. Each open starts
/// from the game as it is.
struct GameDialog {
    game: Option<Game>,
    panel: WeakEntity<AdminGamesPanel>,
    name: Entity<InputState>,
    slug: Entity<InputState>,
    release_date: String,
    role: GameAssetRole,
    staged: HashMap<GameAssetRole, Staged>,
    artwork: HashMap<GameAssetRole, Artwork>,
    pending: bool,
    _subscriptions: Vec<Subscription>,
}

impl ModalView for GameDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl GameDialog {
    fn open(
        game: Option<Game>,
        panel: WeakEntity<AdminGamesPanel>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            let input = |value: &str, max: usize, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    let mut input = InputState::new(window, cx)
                        .validate(move |text, _| text.chars().count() <= max);
                    input.set_value(value.to_owned(), window, cx);
                    input
                })
            };
            let name = input(game.as_ref().map_or("", |game| &game.name), 120, window, cx);
            let slug = input(game.as_ref().map_or("", |game| &game.slug), 64, window, cx);
            let subscriptions = [&name, &slug]
                .into_iter()
                .map(|input| {
                    cx.subscribe_in(input, window, |this: &mut Self, _, event, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => this.submit(window, cx),
                            InputEvent::Change => cx.notify(),
                            _ => {}
                        }
                    })
                })
                .collect();
            let mut this = Self {
                release_date: date_input_value(
                    game.as_ref().and_then(|game| game.release_date.as_deref()),
                ),
                game,
                panel,
                name,
                slug,
                role: GameAssetRole::Grid,
                staged: HashMap::new(),
                artwork: HashMap::new(),
                pending: false,
                _subscriptions: subscriptions,
            };
            this.load_artwork(GameAssetRole::Grid, cx);
            this
        });
        dialog::open(view, window, cx);
    }

    /// Whether the game has SteamGridDB options to browse.
    fn browsable(&self) -> bool {
        self.game
            .as_ref()
            .is_some_and(|game| game.steamgriddb_id.is_some())
    }

    fn live_url(&self, role: GameAssetRole) -> Option<&str> {
        self.game.as_ref().and_then(|game| live_url(game, role))
    }

    /// The image a slot would show once saved, staged changes included.
    fn slot(&self, role: GameAssetRole) -> Option<Preview> {
        match self.staged.get(&role) {
            None => self
                .live_url(role)
                .map(|url| Preview::Remote(url.to_owned())),
            Some(Staged::Remove) => None,
            Some(Staged::File { preview, .. }) => Some(Preview::Local(preview.clone())),
            Some(Staged::Url { preview, .. }) => Some(Preview::Remote(preview.clone())),
        }
    }

    /// The SteamGridDB options for a slot, fetched the first time it's
    /// selected (`SteamGridDBArtworkGrid`'s query).
    fn load_artwork(&mut self, role: GameAssetRole, cx: &mut Context<Self>) {
        let (Some(api), Some(game)) = (AppState::api(cx), &self.game) else {
            return;
        };
        if game.steamgriddb_id.is_none() {
            return;
        }
        match self.artwork.get_mut(&role) {
            None => {
                self.artwork.insert(role, Artwork::Loading);
            }
            Some(Artwork::Failed { retrying, .. }) if !*retrying => *retrying = true,
            Some(_) => return,
        }
        let id = game.id.clone();
        let task = runtime::io(async move {
            match api.game_artwork(&id, role).await {
                Ok(assets) => Ok(assets),
                // One retry is enough for an upstream blip; the admin can ask
                // again.
                Err(_) => api.game_artwork(&id, role).await,
            }
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let artwork = match result {
                    Ok(assets) => Artwork::Loaded(assets),
                    Err(error) => Artwork::Failed {
                        error: error_text(&error, "Couldn't load SteamGridDB artwork"),
                        retrying: false,
                    },
                };
                this.artwork.insert(role, artwork);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Swaps one staged slot.
    fn stage(&mut self, role: GameAssetRole, change: Option<Staged>, cx: &mut Context<Self>) {
        match change {
            Some(change) => self.staged.insert(role, change),
            None => self.staged.remove(&role),
        };
        cx.notify();
    }

    fn select_role(&mut self, role: GameAssetRole, cx: &mut Context<Self>) {
        self.role = role;
        self.load_artwork(role, cx);
        // With nothing to browse, an empty slot has one possible next step, so
        // selecting it goes straight to the file picker.
        if !self.browsable() && self.slot(role).is_none() {
            self.pick_file(role, cx);
        }
        cx.notify();
    }

    /// Opens the file picker for a slot and stages the picked image as is.
    fn pick_file(&mut self, role: GameAssetRole, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            // The web's file input takes JPEG, PNG and WebP.
            let Some(format) = image_format(&path) else {
                return;
            };
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let read = cx
                .background_executor()
                .spawn(async move { std::fs::read(&path) });
            let Ok(bytes) = read.await else { return };
            this.update(cx, |this, cx| {
                let preview = Arc::new(Image::from_bytes(format, bytes.clone()));
                this.stage(
                    role,
                    Some(Staged::File {
                        bytes,
                        name,
                        preview,
                    }),
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn remove(&mut self, role: GameAssetRole, cx: &mut Context<Self>) {
        // With nothing saved in the slot, removing only undoes the staged pick.
        let change = self.live_url(role).is_some().then_some(Staged::Remove);
        self.stage(role, change, cx);
    }

    fn pick(&mut self, asset: &SteamGridAsset, cx: &mut Context<Self>) {
        // Picking what is already saved undoes the staged change instead of
        // rewriting it.
        let change = (self.live_url(self.role) != Some(asset.url.as_str())).then(|| Staged::Url {
            url: asset.url.clone(),
            preview: asset.thumb.clone().unwrap_or_else(|| asset.url.clone()),
        });
        self.stage(self.role, change, cx);
    }

    /// The edited details that differ from the game. Only these are sent: any
    /// write marks the game as customized, which ends its automatic
    /// SteamGridDB refreshes.
    fn details(&self, game: &Game, cx: &App) -> Map<String, Value> {
        let name = self.name.read(cx).value().trim().to_owned();
        let slug = self.slug.read(cx).value().trim().to_owned();
        let mut details = Map::new();
        if name != game.name {
            details.insert("name".into(), name.into());
        }
        if slug != game.slug {
            details.insert("slug".into(), slug.into());
        }
        if self.release_date != date_input_value(game.release_date.as_deref()) {
            details.insert(
                "releaseDate".into(),
                release_date_payload(&self.release_date).into(),
            );
        }
        details
    }

    /// Whether the form can be submitted.
    fn ready(&self, cx: &App) -> bool {
        let filled = |input: &Entity<InputState>| !input.read(cx).value().trim().is_empty();
        match &self.game {
            None => filled(&self.name),
            Some(game) => {
                filled(&self.name)
                    && filled(&self.slug)
                    && (!self.staged.is_empty() || !self.details(game, cx).is_empty())
            }
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.pending || !self.ready(cx) {
            return;
        }
        self.pending = true;
        cx.notify();
        let Some(game) = self.game.clone() else {
            let assets = ROLES
                .into_iter()
                .filter_map(|role| match self.staged.get(&role) {
                    Some(Staged::File { bytes, name, .. }) => {
                        Some((role, bytes.clone(), name.clone()))
                    }
                    _ => None,
                })
                .collect();
            let game = NewGame {
                name: self.name.read(cx).value().trim().to_owned(),
                release_date: release_date_payload(&self.release_date),
                assets,
            };
            let task = runtime::io(async move { api.create_game(game).await });
            cx.spawn_in(window, async move |this, cx| {
                let result = task.await;
                this.update_in(cx, |this, window, cx| {
                    this.pending = false;
                    match result {
                        Ok(game) => {
                            this.panel
                                .update(cx, |panel, cx| panel.upsert(game, cx))
                                .ok();
                            dialog::close(cx.entity_id(), window, cx);
                        }
                        Err(error) => toast::error(error_text(&error, "Couldn't create game"), cx),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
            return;
        };
        // Details, SteamGridDB picks and removals share one request; only
        // uploads need their own. Each step clears what it saved, so a failure
        // partway leaves exactly the unsaved changes staged for a retry.
        let mut patch = self.details(&game, cx);
        let mut uploads = Vec::new();
        for role in ROLES {
            match self.staged.get(&role) {
                None => {}
                Some(Staged::File { bytes, name, .. }) => {
                    uploads.push((role, bytes.clone(), name.clone()))
                }
                Some(Staged::Url { url, .. }) => {
                    patch.insert(url_field(role).into(), url.clone().into());
                }
                Some(Staged::Remove) => {
                    patch.insert(url_field(role).into(), Value::Null);
                }
            }
        }
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<(), String> = async {
                let fail = |error: anyhow::Error| error_text(&error, "Couldn't save changes");
                if !patch.is_empty() {
                    let request = runtime::io({
                        let (api, id) = (api.clone(), game.id.clone());
                        async move { api.update_game(&id, &Value::Object(patch)).await }
                    });
                    let saved = request.await.map_err(fail)?;
                    this.update(cx, |this, cx| {
                        this.saved(saved, cx);
                        this.staged
                            .retain(|_, change| matches!(change, Staged::File { .. }));
                    })
                    .ok();
                }
                for (role, bytes, name) in uploads {
                    let request = runtime::io({
                        let (api, id) = (api.clone(), game.id.clone());
                        async move { api.upload_game_asset(&id, role, bytes, name).await }
                    });
                    let saved = request.await.map_err(fail)?;
                    this.update(cx, |this, cx| {
                        this.saved(saved, cx);
                        this.staged.remove(&role);
                    })
                    .ok();
                }
                Ok(())
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(()) => dialog::close(cx.entity_id(), window, cx),
                    Err(error) => toast::error(error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes over the server's copy of the game, here and in the list.
    fn saved(&mut self, game: Game, cx: &mut Context<Self>) {
        let row = game.clone();
        self.panel
            .update(cx, |panel, cx| panel.upsert(row, cx))
            .ok();
        self.game = Some(game);
        cx.notify();
    }

    /// `GameDetailFields`: name, the slug of an existing game, and the
    /// release date.
    fn detail_fields(&self, cx: &mut Context<Self>) -> Div {
        // `grid-cols-[1.4fr_1fr_1fr]`; a new game's name spans two columns.
        let column = |weight: f32, basis: f32, content: Div| {
            let mut column = div().flex_basis(px(basis)).min_w_0().child(content);
            column.style().flex_grow = Some(weight);
            column
        };
        let view = cx.weak_entity();
        let release = field(
            t("Release date"),
            false,
            DatePicker::new("game-release", self.release_date.clone()).on_change(
                move |value, _, cx| {
                    view.update(cx, |this, cx| {
                        this.release_date = value;
                        cx.notify();
                    })
                    .ok();
                },
            ),
            None,
            None,
            cx,
        );
        let name = field(t("Name"), false, TextField::new(&self.name), None, None, cx);
        let row = div().flex().gap_3();
        if self.game.is_some() {
            let slug = field(t("Slug"), false, TextField::new(&self.slug), None, None, cx);
            row.child(column(1.4, 0., name))
                .child(column(1., 0., slug))
                .child(column(1., 0., release))
        } else {
            row.child(column(2.4, 12., name))
                .child(column(1., 0., release))
        }
    }

    /// `GameArtworkEditor`: the four slots as tiles, the selected slot's
    /// actions, and its SteamGridDB options.
    fn artwork_editor(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let role = self.role;
        let selected = self.slot(role).is_some();
        let disabled = self.pending;
        let tiles: Vec<AnyElement> = ROLES
            .into_iter()
            .enumerate()
            .map(|(index, item)| self.artwork_tile(index, item, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .fs_sm()
                    .line_height(px(16.))
                    .medium()
                    .child(t("Artwork")),
            )
            .child(div().flex().gap_2().children(tiles))
            .child(
                div()
                    .flex()
                    .min_h_7()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .fs_xs()
                            .text_color(p.foreground_muted)
                            .child(role_description(role)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.))
                            .when(selected, |this| {
                                this.child(
                                    Button::new("artwork-remove")
                                        .ghost()
                                        .small()
                                        .icon("trash")
                                        .label(t("Remove"))
                                        .disabled(disabled)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.remove(role, cx)
                                            }),
                                        ),
                                )
                            })
                            .child(
                                Button::new("artwork-upload")
                                    .secondary()
                                    .small()
                                    .icon("upload")
                                    .label(if selected { t("Replace") } else { t("Upload") })
                                    .disabled(disabled)
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.pick_file(role, cx)),
                                    ),
                            ),
                    ),
            )
            .when(self.browsable(), |this| this.child(self.steamgrid(cx)))
    }

    /// `ArtworkTile`.
    fn artwork_tile(
        &self,
        index: usize,
        role: GameAssetRole,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let selected = role == self.role;
        let changed = self.game.is_some() && self.staged.contains_key(&role);
        let image = self.slot(role).map(|preview| match preview {
            Preview::Local(image) => Some(image),
            Preview::Remote(url) => {
                let url = AppState::api(cx).map(|api| api.resolve(&url))?;
                images::remote(&url, cx)
            }
        });
        let (hover_border, hover_fg) = (p.border_strong, p.foreground);
        div()
            .id(("artwork-tile", index))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(6.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .map(|this| {
                if selected {
                    this.border_color(p.accent_border)
                        .bg(p.surface_raised)
                        .text_color(p.foreground)
                } else {
                    this.border_color(p.border)
                        .text_color(p.foreground_muted)
                        .hover(move |style| style.border_color(hover_border).text_color(hover_fg))
                }
            })
            .map(|this| {
                if self.pending {
                    this.opacity(0.6)
                } else {
                    this.cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.select_role(role, cx)))
                }
            })
            .child(
                div()
                    .flex()
                    .h_16()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded(px(RADIUS_MD))
                    .bg(p.surface_sunken)
                    .map(|this| match image {
                        Some(Some(image)) => {
                            this.child(img(image).size_full().object_fit(ObjectFit::Contain))
                        }
                        Some(None) => this,
                        // An empty slot reads as an outline waiting to be
                        // filled.
                        None => this
                            .border_1()
                            .border_dashed()
                            .border_color(p.border_strong)
                            .child(icon_sized("image", 16., p.foreground_faint)),
                    }),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .px(px(2.))
                    .fs_xs()
                    .line_height(px(16.))
                    .semibold()
                    .child(div().truncate().child(role_label(role)))
                    .when(changed, |this| {
                        this.child(
                            div()
                                .id(("artwork-unsaved", index))
                                .flex_none()
                                .size(px(6.))
                                .rounded_full()
                                .bg(p.accent)
                                .tooltip(|window, cx| Tooltip::new(t("Unsaved")).build(window, cx)),
                        )
                    }),
            )
            .into_any_element()
    }

    /// `SteamGridDBArtworkGrid` for the selected slot.
    fn steamgrid(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let role = self.role;
        let label = role_label(role);
        let (columns, ratio) = tile_shape(role);
        let tile_height = (EDITOR_WIDTH - 8. * (columns - 1) as f32) / columns as f32 / ratio;
        let grid = |tiles: Vec<AnyElement>| {
            let rows = tiles.len().div_ceil(columns);
            let mut tiles = tiles.into_iter();
            div().flex().flex_col().gap_2().children((0..rows).map(|_| {
                let row: Vec<AnyElement> = tiles.by_ref().take(columns).collect();
                let filler = columns - row.len();
                div()
                    .flex()
                    .gap_2()
                    .children(
                        row.into_iter()
                            .map(|tile| div().flex_1().min_w_0().child(tile)),
                    )
                    .children((0..filler).map(|_| div().flex_1()))
            }))
        };
        let assets = match self.artwork.get(&role) {
            None | Some(Artwork::Loading) => {
                return grid(
                    (0..12)
                        .map(|_| {
                            Skeleton::new()
                                .h(px(tile_height))
                                .rounded(px(RADIUS_MD))
                                .into_any_element()
                        })
                        .collect(),
                )
                .into_any_element();
            }
            Some(Artwork::Failed { error, retrying }) => {
                return callout(
                    Tone::Danger,
                    Some("circle-alert"),
                    div().flex().flex_col().gap_2().child(error.clone()).child(
                        div().flex().child(
                            Button::new("artwork-retry")
                                .outline()
                                .small()
                                .loading(*retrying)
                                .label(if *retrying {
                                    t("Loading…")
                                } else {
                                    t("Try again")
                                })
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.load_artwork(role, cx)),
                                ),
                        ),
                    ),
                    cx,
                )
                .into_any_element();
            }
            Some(Artwork::Loaded(assets)) => assets,
        };
        if assets.is_empty() {
            return div()
                .fs_sm()
                .text_color(p.foreground_muted)
                .child(tf(
                    "No {label} artwork on SteamGridDB.",
                    &[("label", &label)],
                ))
                .into_any_element();
        }
        // What the slot would hold once saved, if it is a remote image.
        let selected_url = match self.staged.get(&role) {
            Some(Staged::Url { url, .. }) => Some(url.as_str()),
            Some(_) => None,
            None => self.live_url(role),
        };
        let hover_border = p.border_strong;
        let tiles = assets
            .iter()
            .enumerate()
            .map(|(index, asset)| {
                let selected = selected_url == Some(asset.url.as_str());
                // Logos and icons have no thumbnail, so the full image stands
                // in.
                let src = asset.thumb.as_deref().unwrap_or(&asset.url);
                let image = images::remote(src, cx);
                let failed = images::failed(src, cx);
                // SteamGridDB's style and size tell near-identical options
                // apart.
                let details: Vec<String> = asset
                    .style
                    .clone()
                    .into_iter()
                    .chain(
                        asset
                            .width
                            .zip(asset.height)
                            .map(|(width, height)| format!("{width}×{height}")),
                    )
                    .collect();
                let tooltip: SharedString = if details.is_empty() {
                    label.clone()
                } else {
                    details.join(" · ").into()
                };
                let asset = asset.clone();
                div()
                    .id(("artwork-option", index))
                    .relative()
                    .w_full()
                    .overflow_hidden()
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .map(|this| {
                        if selected {
                            this.border_color(p.accent_border)
                        } else {
                            this.border_color(p.border)
                                .hover(move |style| style.border_color(hover_border))
                        }
                    })
                    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                    .map(|this| {
                        if self.pending {
                            this.opacity(0.6)
                        } else {
                            this.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| this.pick(&asset, cx)))
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(tile_height))
                            .bg(p.surface_sunken)
                            .map(|this| match image {
                                Some(image) => this
                                    .child(img(image).size_full().object_fit(ObjectFit::Contain)),
                                None if failed => {
                                    this.child(icon_sized("image-off", 16., p.foreground_faint))
                                }
                                None => this,
                            }),
                    )
                    .when(selected, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_1()
                                .right_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size_5()
                                .rounded_full()
                                .bg(p.accent)
                                .child(icon_sized("check", 12., p.accent_foreground)),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        grid(tiles).into_any_element()
    }
}

impl Render for GameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = cx.entity_id();
        let (title, description, idle, pending) = match &self.game {
            None => (t("New custom game"), None, t("Create"), t("Creating…")),
            Some(game) => (
                t("Edit game"),
                (game.source.as_deref() == Some("steamgriddb"))
                    .then(|| t("Customizations stop automatic SteamGridDB updates for this game.")),
                t("Save"),
                t("Saving…"),
            ),
        };
        let ready = self.ready(cx);
        let max_height = f32::from(window.viewport_size().height) * 0.7;
        dialog::panel(640., cx)
            .child(dialog::header(title, description, cx))
            .child(
                // `GameEditorBody`: the error sits below the scroll area, next
                // to the button that caused it.
                div()
                    .id("game-editor")
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .my_3()
                    .py_1()
                    .max_h(px(max_height))
                    .overflow_y_scroll()
                    .smooth_scroll(None)
                    .child(self.detail_fields(cx))
                    .child(self.artwork_editor(cx)),
            )
            .child(
                dialog::footer()
                    .child(
                        Button::new("game-cancel")
                            .ghost()
                            .label(t("Cancel"))
                            .disabled(self.pending)
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("game-save")
                            .map(|button| {
                                if self.pending {
                                    button.loading(true).label(pending)
                                } else {
                                    button.label(idle)
                                }
                            })
                            .disabled(self.pending || !ready)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

/// `GAME_ASSET_FIELDS` labels.
fn role_label(role: GameAssetRole) -> SharedString {
    match role {
        GameAssetRole::Grid => t("Cover"),
        GameAssetRole::Hero => t("Banner"),
        GameAssetRole::Logo => t("Logo"),
        GameAssetRole::Icon => t("Icon"),
    }
}

/// `GAME_ASSET_FIELDS` descriptions.
fn role_description(role: GameAssetRole) -> SharedString {
    match role {
        GameAssetRole::Grid => t("Vertical box art"),
        GameAssetRole::Hero => t("Wide page header"),
        GameAssetRole::Logo => t("Transparent wordmark"),
        GameAssetRole::Icon => t("Square app tile"),
    }
}

/// `GAME_ASSET_URL`: the field holding a role's image.
fn url_field(role: GameAssetRole) -> &'static str {
    match role {
        GameAssetRole::Grid => "gridUrl",
        GameAssetRole::Hero => "heroUrl",
        GameAssetRole::Logo => "logoUrl",
        GameAssetRole::Icon => "iconUrl",
    }
}

fn live_url(game: &Game, role: GameAssetRole) -> Option<&str> {
    match role {
        GameAssetRole::Grid => game.grid_url.as_deref(),
        GameAssetRole::Hero => game.hero_url.as_deref(),
        GameAssetRole::Logo => game.logo_url.as_deref(),
        GameAssetRole::Icon => game.icon_url.as_deref(),
    }
}

/// `TILE_COLUMNS` and `TILE_ASPECT`: SteamGridDB options take the shape the
/// server renders their slot to; wide frames get fewer, larger tiles.
fn tile_shape(role: GameAssetRole) -> (usize, f32) {
    match role {
        GameAssetRole::Grid => (6, 3. / 4.),
        GameAssetRole::Hero => (3, 96. / 31.),
        GameAssetRole::Logo => (4, 5. / 2.),
        GameAssetRole::Icon => (8, 1.),
    }
}

fn image_format(path: &Path) -> Option<ImageFormat> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::Webp),
        _ => None,
    }
}

/// `dateInputValue`: the UTC day of a stored release date.
fn date_input_value(release_date: Option<&str>) -> String {
    release_date
        .and_then(|value| OffsetDateTime::parse(value, &Iso8601::DEFAULT).ok())
        .map(|date| date_picker::serialize(date.to_offset(UtcOffset::UTC).date()))
        .unwrap_or_default()
}

/// `releaseDatePayload`: the picked day at midnight UTC.
fn release_date_payload(value: &str) -> Option<String> {
    date_picker::parse(value).map(|date| format!("{}T00:00:00.000Z", date_picker::serialize(date)))
}
