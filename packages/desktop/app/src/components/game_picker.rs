//! The game picker (`GameCombobox`): searches the server's games and
//! SteamGridDB as the user types. Picking a SteamGridDB title adds it to the
//! server first (`games.resolve`).

use std::time::Duration;

use gpui_kit::component::Size;
use gpui_kit::component::input::{Enter, Escape, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::GameRef;
use crate::api::upload::SteamGridDbGame;
use crate::app::AppState;
use crate::components::metadata::bare_input;
use crate::i18n::{t, tp};
use crate::runtime;
use crate::settings::panel::error_message;
use crate::theme::ActivePalette;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_MD, TextScale, game_icon, icon_sized};

const PAGE_SIZE: usize = 6;
const DEBOUNCE: Duration = Duration::from_millis(200);
/// `max-h-[min(--spacing(72)-(--spacing(9)), …)]` of the combobox list.
const LIST_MAX_HEIGHT: f32 = 252.;

pub enum GameComboboxEvent {
    Change(Option<Box<GameRef>>),
    /// A press outside the input and its list.
    Dismiss,
}

/// How the input is drawn: the form field, or the clip metadata form's
/// chip-shaped inline picker (`INLINE_PICKER_INPUT_CLASS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameComboboxStyle {
    #[default]
    Field,
    Inline,
}

/// A row of the list (`GameComboboxItem`): a server game, or a
/// SteamGridDB title that still needs resolving.
#[derive(Clone, Debug)]
struct Item {
    id: String,
    name: String,
    year: Option<i32>,
    icon: Option<String>,
    game: Option<GameRef>,
    steamgriddb_id: Option<i64>,
    types: Vec<String>,
    verified: bool,
}

impl Item {
    fn local(game: &GameRef) -> Self {
        Self {
            id: game.id.clone(),
            name: game.name.clone(),
            year: game
                .release_date
                .as_deref()
                .and_then(|date| date.get(..4)?.parse().ok()),
            icon: game.icon_url.clone().or_else(|| game.logo_url.clone()),
            game: Some(game.clone()),
            steamgriddb_id: None,
            types: Vec::new(),
            verified: false,
        }
    }

    fn remote(game: &SteamGridDbGame) -> Self {
        Self {
            id: format!("sgdb:{}", game.id),
            name: game.name.clone(),
            year: game
                .release_date
                .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
                .map(|date| date.year()),
            icon: game.icon_url.clone().or_else(|| game.logo_url.clone()),
            game: None,
            steamgriddb_id: Some(game.id),
            types: game.types.clone(),
            verified: game.verified,
        }
    }
}

/// What a search returned for `query`.
struct Results<T> {
    query: String,
    rows: Result<Vec<T>, ()>,
}

pub struct GameCombobox {
    input: Entity<InputState>,
    value: Option<GameRef>,
    style: GameComboboxStyle,
    allow_clear: bool,
    disabled: bool,
    invalid: bool,
    open: bool,
    /// The input text once it settled for the debounce.
    query: String,
    /// Local results stay up while the next query loads (keepPreviousData).
    local: Option<Results<GameRef>>,
    remote: Option<Results<SteamGridDbGame>>,
    highlighted: usize,
    visible: usize,
    /// The name of a SteamGridDB pick still being added to the server.
    resolving: Option<String>,
    generation: u64,
    list_bounds: Option<Bounds<Pixels>>,
    _subscription: Subscription,
}

impl EventEmitter<GameComboboxEvent> for GameCombobox {}

impl GameCombobox {
    pub fn new(
        value: Option<GameRef>,
        placeholder: SharedString,
        style: GameComboboxStyle,
        allow_clear: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = value
            .as_ref()
            .map(|game| game.name.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(name)
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let InputEvent::Change = event {
                this.on_type(cx);
            }
        });
        Self {
            input,
            value,
            style,
            allow_clear,
            disabled: false,
            invalid: false,
            open: false,
            query: String::new(),
            local: None,
            remote: None,
            highlighted: 0,
            visible: PAGE_SIZE,
            resolving: None,
            generation: 0,
            list_bounds: None,
            _subscription: subscription,
        }
    }

    /// Shows `value` (a new value from the owner), replacing the typed text.
    pub fn set_value(
        &mut self,
        value: Option<GameRef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.value == value {
            return;
        }
        let name = value
            .as_ref()
            .map(|game| game.name.clone())
            .unwrap_or_default();
        self.value = value;
        self.input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.open = false;
        }
        self.input.update(cx, |input, cx| {
            input.set_disabled(disabled || self.resolving.is_some(), cx)
        });
        cx.notify();
    }

    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        self.invalid = invalid;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn on_type(&mut self, cx: &mut Context<Self>) {
        self.open = true;
        self.highlighted = 0;
        self.generation += 1;
        let generation = self.generation;
        let query = self.text(cx).trim().to_owned();
        let Some(api) = AppState::api(cx) else { return };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let current = this
                .update(cx, |this, cx| {
                    let current = this.generation == generation;
                    if current && this.query != query {
                        this.query = query.clone();
                        this.visible = PAGE_SIZE;
                        cx.notify();
                    }
                    current
                })
                .unwrap_or(false);
            if !current || query.is_empty() {
                return;
            }
            let (local_api, remote_api) = (api.clone(), api);
            let (local_query, remote_query) = (query.clone(), query.clone());
            let local =
                runtime::io(async move { local_api.search_local_games(&local_query).await });
            let remote =
                runtime::io(async move { remote_api.search_steamgriddb(&remote_query).await });
            let local = local.await;
            this.update(cx, |this, cx| {
                this.local = Some(Results {
                    query: query.clone(),
                    rows: local.map_err(|error| log::warn!("Game search failed: {error:#}")),
                });
                this.highlighted = 0;
                cx.notify();
            })
            .ok();
            let remote = remote.await;
            this.update(cx, |this, cx| {
                this.remote = Some(Results {
                    query,
                    rows: remote
                        .map_err(|error| log::debug!("SteamGridDB search failed: {error:#}")),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The list for the settled query (`effectiveItems`): the current game
    /// when it matches, server games, then SteamGridDB titles the server
    /// doesn't have yet, ranked together.
    fn items(&self, cx: &App) -> Vec<Item> {
        let query = normalize(&self.query);
        if query.is_empty() {
            return Vec::new();
        }
        let typed = normalize(&self.text(cx));
        let mut items: Vec<Item> = Vec::new();
        if let Some(value) = self
            .value
            .as_ref()
            .filter(|value| normalize(&value.name).contains(&query))
        {
            items.push(Item::local(value));
        }
        if let Some(Results { rows: Ok(rows), .. }) = &self.local {
            for game in rows {
                if !items.iter().any(|item| item.id == game.id) {
                    items.push(Item::local(game));
                }
            }
        }
        if let Some(Results {
            query: remote_query,
            rows: Ok(rows),
        }) = &self.remote
            && normalize(remote_query) == query
            && typed == query
        {
            let known: Vec<i64> = items
                .iter()
                .filter_map(|item| item.game.as_ref()?.steamgriddb_id)
                .collect();
            items.extend(
                rows.iter()
                    .filter(|row| !known.contains(&row.id))
                    .map(Item::remote),
            );
        }
        rank(items, &query)
    }

    /// Why the list is empty (`ComboboxEmpty`).
    fn empty_text(&self) -> SharedString {
        let current = |query: &str| normalize(query) == normalize(&self.query);
        if matches!(&self.local, Some(results) if results.rows.is_err() && current(&results.query))
        {
            t("Couldn't load games")
        } else if matches!(&self.remote, Some(results) if results.rows.is_err() && current(&results.query))
        {
            t("Couldn't reach SteamGridDB")
        } else if self.query.trim().is_empty() {
            t("Start typing to search")
        } else {
            t("No matches")
        }
    }

    fn pick(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.input.update(cx, |input, cx| {
            input.set_value(item.name.clone(), window, cx)
        });
        if let Some(game) = item.game {
            self.value = Some(game.clone());
            cx.emit(GameComboboxEvent::Change(Some(Box::new(game))));
            cx.notify();
            return;
        }
        let (Some(steamgriddb_id), Some(api)) = (item.steamgriddb_id, AppState::api(cx)) else {
            return;
        };
        self.resolving = Some(item.name);
        self.input
            .update(cx, |input, cx| input.set_disabled(true, cx));
        let request = runtime::io(async move { api.resolve_game(steamgriddb_id).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            this.update_in(cx, |this, window, cx| {
                this.resolving = None;
                let disabled = this.disabled;
                this.input
                    .update(cx, |input, cx| input.set_disabled(disabled, cx));
                match result {
                    Ok(game) => {
                        this.input.update(cx, |input, cx| {
                            input.set_value(game.name.clone(), window, cx)
                        });
                        this.value = Some(game.clone());
                        cx.emit(GameComboboxEvent::Change(Some(Box::new(game))));
                    }
                    Err(error) => {
                        // Back to what the owner still has selected.
                        let name = this
                            .value
                            .as_ref()
                            .map(|game| game.name.clone())
                            .unwrap_or_default();
                        this.input
                            .update(cx, |input, cx| input.set_value(name, window, cx));
                        toast::error(error_message(&error, "Couldn't add game"), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.value = None;
        self.open = false;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.emit(GameComboboxEvent::Change(None));
        cx.notify();
    }

    fn visible_items(&self, cx: &App) -> (Vec<Item>, usize) {
        let items = self.items(cx);
        let total = items.len();
        (items.into_iter().take(self.visible).collect(), total)
    }

    fn move_highlight(&mut self, step: isize, cx: &mut Context<Self>) {
        let (items, _) = self.visible_items(cx);
        if items.is_empty() {
            return;
        }
        let len = items.len() as isize;
        self.highlighted = ((self.highlighted as isize + step + len) % len) as usize;
        cx.notify();
    }

    /// The game the input shows: hidden while the text is being edited away
    /// from it, so the icon turns back into the search glyph.
    fn shown_value(&self, cx: &App) -> Option<(String, Option<String>)> {
        if let Some(name) = &self.resolving {
            return Some((name.clone(), None));
        }
        let value = self.value.as_ref()?;
        (self.text(cx).trim().to_lowercase() == value.name.trim().to_lowercase())
            .then(|| (value.name.clone(), game_icon_url(value, cx)))
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.palette().clone();
        let (items, total) = self.visible_items(cx);
        let selected = self.value.as_ref().map(|game| game.id.clone());
        let highlighted = self.highlighted.min(items.len().saturating_sub(1));
        let entity = cx.entity().downgrade();
        let more = total.saturating_sub(items.len());
        let empty = items.is_empty().then(|| self.empty_text());
        div()
            .id("game-combobox-list")
            .occlude()
            .absolute()
            .top_full()
            .left_0()
            .w_full()
            .mt(px(6.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.foreground.opacity(0.1))
            .bg(p.surface_raised)
            .text_color(p.foreground)
            .shadow(vec![BoxShadow {
                color: black().opacity(0.5),
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(-2.),
                inset: false,
            }])
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // Keep the input focused, so the list stays open.
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        entity
                            .update(cx, |this, _| this.list_bounds = Some(bounds))
                            .ok();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .map(|this| match empty {
                Some(text) => this.child(
                    div()
                        .flex()
                        .justify_center()
                        .w_full()
                        .py_2()
                        .fs_sm()
                        .text_color(p.foreground_dim)
                        .child(text),
                ),
                None => this.child(
                    div()
                        .id("game-combobox-items")
                        .flex()
                        .flex_col()
                        .max_h(px(LIST_MAX_HEIGHT))
                        .overflow_y_scroll()
                        .smooth_scroll(None)
                        .p_1()
                        .children(items.into_iter().enumerate().map(|(index, item)| {
                            let active = index == highlighted;
                            let checked = selected.as_deref() == Some(item.id.as_str());
                            let fg = if active {
                                p.accent_foreground
                            } else {
                                p.foreground
                            };
                            let faint = if active {
                                p.accent_foreground
                            } else {
                                p.foreground_faint
                            };
                            div()
                                .id(SharedString::from(format!("game-{}", item.id)))
                                .relative()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_2()
                                .h(px(32.))
                                .pl(px(10.))
                                .pr(px(36.))
                                .rounded(px(RADIUS_MD))
                                .when(active, |this| this.bg(p.accent))
                                .child(game_icon(
                                    &item.name,
                                    absolute_url(item.icon.as_deref(), cx).as_deref(),
                                    16.,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .fs_sm()
                                                .semibold()
                                                .text_color(fg)
                                                .child(item.name.clone()),
                                        )
                                        .when_some(item.year, |this, year| {
                                            this.child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .fs_xs()
                                                    .text_color(faint)
                                                    .child(format!("-{year}")),
                                            )
                                        }),
                                )
                                .when(checked, |this| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .right(px(8.))
                                            .child(icon_sized("check", 16., fg)),
                                    )
                                })
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    if *hovered && this.highlighted != index {
                                        this.highlighted = index;
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick(item.clone(), window, cx)
                                }))
                        }))
                        .when(more > 0, |this| {
                            let hover_bg = p.accent;
                            let hover_fg = p.accent_foreground;
                            this.child(
                                div()
                                    .id("game-combobox-more")
                                    .flex()
                                    .flex_none()
                                    .w_full()
                                    .items_center()
                                    .justify_center()
                                    .py_2()
                                    .rounded(px(RADIUS_MD))
                                    .fs_xs()
                                    .text_color(p.foreground_muted)
                                    .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                                    .child(tp(
                                        more.min(PAGE_SIZE) as u64,
                                        "Show one more",
                                        "Show {count} more",
                                        &[],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.visible += PAGE_SIZE;
                                        cx.notify();
                                    })),
                            )
                        }),
                ),
            })
    }
}

impl Render for GameCombobox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let disabled = self.disabled || self.resolving.is_some();
        let shown = self.shown_value(cx);
        let inline = self.style == GameComboboxStyle::Inline;
        let (border, bg) = if self.invalid {
            (p.danger, p.danger_soft)
        } else if focused {
            (p.accent_border, p.surface_raised)
        } else if inline {
            (p.border, p.surface_raised)
        } else {
            (p.border, p.input)
        };
        let ring = if self.invalid {
            Some(p.danger.opacity(0.15))
        } else if focused {
            Some(p.accent_border.opacity(0.2))
        } else {
            None
        };
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        let show_clear = self.allow_clear && shown.is_some() && !disabled;
        let list = (self.open && !disabled).then(|| self.render_list(cx));
        div()
            .relative()
            .w_full()
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                if this.open {
                    this.move_highlight(1, cx);
                } else {
                    this.open = true;
                    this.highlighted = 0;
                    cx.notify();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.open {
                    cx.stop_propagation();
                    this.move_highlight(-1, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                if !this.open {
                    return;
                }
                cx.stop_propagation();
                let (items, _) = this.visible_items(cx);
                if let Some(item) = items.get(this.highlighted).cloned() {
                    this.pick(item, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.open {
                    cx.stop_propagation();
                    this.open = false;
                    cx.notify();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                let in_list = this.open
                    && this
                        .list_bounds
                        .is_some_and(|bounds| bounds.contains(&event.position));
                if in_list {
                    return;
                }
                this.open = false;
                cx.emit(GameComboboxEvent::Dismiss);
                cx.notify();
            }))
            .child(
                div()
                    .id("game-combobox-input")
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(32.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(border)
                    .bg(bg)
                    .text_color(p.foreground)
                    .fs_sm()
                    .when(inline, |this| this.line_height(px(16.)).semibold())
                    .when_some(ring, |this, color| {
                        this.shadow(vec![BoxShadow {
                            color,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(2.),
                            inset: true,
                        }])
                    })
                    .when(!focused && !self.invalid && !disabled, |this| {
                        this.hover(move |style| style.border_color(hover_border).bg(hover_bg))
                    })
                    .when(disabled, |this| this.opacity(0.5))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.disabled {
                            return;
                        }
                        this.focus(window, cx);
                        if !this.open {
                            this.open = true;
                            this.highlighted = 0;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .pl(px(if inline { 10. } else { 8. }))
                            .map(|this| match &shown {
                                Some((name, icon)) => {
                                    this.child(game_icon(name, icon.as_deref(), 16., cx))
                                }
                                None => this.child(icon_sized("search", 16., p.foreground_faint)),
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl(px(if inline { 8. } else { 6. }))
                            .pr(px(if show_clear { 6. } else { 12. }))
                            .child(bare_input(&self.input, Size::XSmall, 13., 16., disabled)),
                    )
                    .when(show_clear, |this| {
                        this.child(
                            div().flex_none().pr(px(3.)).child(
                                Button::new("game-combobox-clear")
                                    .ghost()
                                    .size(ButtonSize::IconSm)
                                    .icon("x")
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.clear(window, cx)),
                                    ),
                            ),
                        )
                    }),
            )
            .when_some(list, |this, list| {
                this.child(deferred(list).with_priority(1))
            })
    }
}

/// Folds accents, marks, and punctuation, for matching game names
/// (`normalizeGameSearchText`).
/// A game's icon, else its logo, as an absolute URL: the server stores its
/// own assets as paths (`GameIcon`'s `src`).
pub fn game_icon_url(game: &GameRef, cx: &App) -> Option<String> {
    absolute_url(game.icon_url.as_deref().or(game.logo_url.as_deref()), cx)
}

fn absolute_url(url: Option<&str>, cx: &App) -> Option<String> {
    let url = url?;
    Some(AppState::api(cx).map_or_else(|| url.to_owned(), |api| api.resolve(url)))
}

fn normalize(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut space = false;
    for c in value.chars().map(fold_accent) {
        if c.is_ascii_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c.to_ascii_lowercase());
        } else if !matches!(c, '™' | '®' | '©') {
            space = true;
        }
    }
    out
}

/// The base letter of a Latin letter with a diacritic (NFKD minus the
/// combining marks), for the letters game names use.
fn fold_accent(c: char) -> char {
    match c {
        'à'..='å' => 'a',
        'À'..='Å' => 'A',
        'ç' => 'c',
        'Ç' => 'C',
        'è'..='ë' => 'e',
        'È'..='Ë' => 'E',
        'ì'..='ï' => 'i',
        'Ì'..='Ï' => 'I',
        'ñ' => 'n',
        'Ñ' => 'N',
        'ò'..='ö' | 'ø' => 'o',
        'Ò'..='Ö' | 'Ø' => 'O',
        'ù'..='ü' => 'u',
        'Ù'..='Ü' => 'U',
        'ý' | 'ÿ' => 'y',
        'Ý' => 'Y',
        other => other,
    }
}

/// Orders the list by how well each name matches (`rankGameComboboxItems`).
fn rank(items: Vec<Item>, query: &str) -> Vec<Item> {
    let mut scored: Vec<(i32, usize, Item)> = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let name = normalize(&item.name);
            let mut score = if name == query {
                1000
            } else if name.starts_with(query) {
                600
            } else if name.contains(query) {
                250
            } else {
                0
            };
            if item.game.is_some() {
                score += 140;
            }
            if item.verified {
                score += 80;
            }
            let types: Vec<String> = item.types.iter().map(|kind| kind.to_lowercase()).collect();
            if types.iter().any(|kind| kind == "game") {
                score += 40;
            }
            if types
                .iter()
                .any(|kind| matches!(kind.as_str(), "dlc" | "demo" | "mod"))
            {
                score -= 160;
            }
            (score, index, item)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, item)| item).collect()
}
