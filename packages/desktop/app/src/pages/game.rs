//! A game's page (`GameDetailPageInner`, `GameHeader`): the hero banner,
//! then the creator chips with the media and sort menus over the game's
//! feed. Clips open in the viewer over the page.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::browse::is_not_found;
use crate::api::{Clip, FeedQuery, FeedSort, Game, GameCreator, MediaFilter};
use crate::app::AppState;
use crate::components::browse::{
    FilterChip, filter_chip_rail, pinned, route_not_found, user_display_name,
};
use crate::components::clip_card::{clip_grid, load_error, loading_state};
use crate::components::game_card::game_display_name;
use crate::components::media::{banner_height, media_placeholder, scrim};
use crate::components::paged::{Page, Paged, Request, near_end, sentinel, spawn_page};
use crate::components::toolbar::{SortOption, sort_menu, sort_options, toolbar};
use crate::format;
use crate::i18n::{t, tp};
use crate::pages::GamesRevision;
use crate::pages::feed::opener;
use crate::router::Route;
use crate::runtime;
use crate::shell::replace_route;
use crate::theme::ActivePalette;
use crate::ui::menu::Popup;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{CONTENT_PADDING, EmptySize, RAIL_WIDTH, TextScale, content_empty_state, spinner};

const FEED_PAGE_LIMIT: u32 = 20;

/// The scroll region's children: the hero, the toolbar, and the feed.
const TOOLBAR_INDEX: usize = 1;

enum GameState {
    Loading,
    Ready(Box<Game>),
    NotFound,
    Failed,
}

pub struct GamePage {
    slug: String,
    media: MediaFilter,
    sort: FeedSort,
    /// The creator (user id) the feed is narrowed to.
    creator: Option<String>,
    game: GameState,
    /// How many creators posted in any media kind; with none the game has no
    /// public posts and the toolbar has nothing to filter.
    creator_count: Option<usize>,
    /// The creators of the selected media kind, for the chips.
    creators: Vec<GameCreator>,
    feed: Paged<Clip>,
    media_open: Popup,
    sort_open: Popup,
    scroll: ScrollHandle,
    chip_scroll: ScrollHandle,
}

impl GamePage {
    pub fn new(
        slug: String,
        media: MediaFilter,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut page = Self {
            slug,
            media,
            sort: FeedSort::Recent,
            creator: None,
            game: GameState::Loading,
            creator_count: None,
            creators: Vec::new(),
            feed: Paged::default(),
            media_open: Popup::default(),
            sort_open: Popup::default(),
            scroll: ScrollHandle::new(),
            chip_scroll: ScrollHandle::new(),
        };
        cx.observe_global::<GamesRevision>(|this, cx| this.refresh(cx))
            .detach();
        page.load_game(cx);
        page.load_creators(MediaFilter::All, cx);
        page.load_creators(media, cx);
        page
    }

    /// Games or clips changed elsewhere (`invalidateGameQueries`): refetches
    /// the header, the creators, and the feed's first page behind what is on
    /// screen.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (Some(api), GameState::Ready(_)) = (AppState::api(cx), &self.game) else {
            return;
        };
        let slug = self.slug.clone();
        let task = runtime::io(async move { api.game(&slug, MediaFilter::All).await });
        cx.spawn(async move |this, cx| {
            if let Ok(game) = task.await {
                this.update(cx, |this, cx| {
                    this.game = GameState::Ready(Box::new(game));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        self.load_creators(MediaFilter::All, cx);
        self.load_creators(self.media, cx);
        let request = self.feed.refresh();
        self.fetch_feed(request, cx);
    }

    fn load_game(&mut self, cx: &mut Context<Self>) {
        self.game = GameState::Loading;
        let Some(api) = AppState::api(cx) else { return };
        let slug = self.slug.clone();
        // The header counts posts of every media kind.
        let task = runtime::io(async move { api.game(&slug, MediaFilter::All).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.game = match result {
                    Ok(game) => GameState::Ready(Box::new(game)),
                    Err(error) if is_not_found(&error) => GameState::NotFound,
                    Err(error) => {
                        log::warn!("Couldn't load game {}: {error:#}", this.slug);
                        GameState::Failed
                    }
                };
                if matches!(this.game, GameState::Ready(_)) {
                    this.reload_feed(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn load_creators(&mut self, media: MediaFilter, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let slug = self.slug.clone();
        let task = runtime::io(async move { api.game_creators(&slug, media).await });
        cx.spawn(async move |this, cx| {
            let Ok(response) = task.await else { return };
            this.update(cx, |this, cx| {
                if media == MediaFilter::All {
                    this.creator_count = Some(response.creators.len());
                }
                if media == this.media {
                    this.creators = response.creators;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reload_feed(&mut self, keep: bool, cx: &mut Context<Self>) {
        let request = self.feed.restart(keep);
        self.fetch_feed(request, cx);
        cx.notify();
    }

    fn fetch_feed(&mut self, request: Request, cx: &mut Context<Self>) {
        let (Some(api), GameState::Ready(game)) = (AppState::api(cx), &self.game) else {
            return;
        };
        let query = FeedQuery {
            media: self.media,
            sort: self.sort,
            game_id: Some(game.id.clone()),
            author_id: self.creator.clone(),
            limit: Some(FEED_PAGE_LIMIT),
            cursor: request.cursor.clone(),
            ..Default::default()
        };
        spawn_page(
            request,
            async move { api.feed(query).await.map(Page::from) },
            |this: &mut Self| &mut this.feed,
            cx,
        );
    }

    fn set_media(&mut self, media: MediaFilter, cx: &mut Context<Self>) {
        self.media_open.dismiss();
        if self.media != media {
            self.media = media;
            self.creators.clear();
            replace_route(
                Route::Game {
                    slug: self.slug.clone(),
                    media,
                },
                cx,
            );
            self.load_creators(media, cx);
            self.reload_feed(true, cx);
        }
        cx.notify();
    }

    fn set_sort(&mut self, sort: FeedSort, cx: &mut Context<Self>) {
        self.sort_open.dismiss();
        if self.sort != sort {
            self.sort = sort;
            self.reload_feed(true, cx);
        }
        cx.notify();
    }

    fn set_creator(&mut self, creator: Option<String>, cx: &mut Context<Self>) {
        if self.creator != creator {
            self.creator = creator;
            self.reload_feed(true, cx);
        }
    }

    /// `GameHeroBanner`: the hero art with the logo or name and the post
    /// count over a dark fade.
    fn render_hero(&self, game: &Game, width: f32, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let api = AppState::api(cx);
        let mut image = |url: &Option<String>| {
            let url = api.as_ref()?.resolve(url.as_deref()?);
            crate::images::remote(&url, cx)
        };
        let hero = image(&game.hero_url);
        let logo = image(&game.logo_url);
        let seed = if game.slug.is_empty() {
            &game.id
        } else {
            &game.slug
        };
        let year = game
            .release_date
            .as_deref()
            .and_then(|date| date.get(..4)?.parse::<u32>().ok());
        let name = game_display_name(game);
        let stat = div()
            .flex()
            .items_baseline()
            .gap(px(4.))
            .child(
                div()
                    .semibold()
                    .text_color(white())
                    .child(format::count(game.clip_count)),
            )
            .child(tp(game.clip_count, "post", "posts", &[]));
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(banner_height(width)))
            .overflow_hidden()
            .bg(p.surface_raised)
            .child(media_placeholder(
                seed,
                game.hero_blur_hash
                    .as_deref()
                    .or(game.grid_blur_hash.as_deref()),
                0.,
                cx,
            ))
            .when_some(hero, |this, hero| {
                this.child(
                    img(hero)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                scrim(0.95, 0.6, 0.)
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(2. / 3.)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .flex()
                    .items_end()
                    .gap(px(16.))
                    .p(px(24.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(12.))
                                    .map(|this| match logo {
                                        Some(logo) => this.child(
                                            img(logo)
                                                .h(px(64.))
                                                .max_w(px(384f32.min(width * 0.58)))
                                                .object_fit(ObjectFit::Contain),
                                        ),
                                        None => this.child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .fs_3xl()
                                                .semibold()
                                                .text_color(white())
                                                .child(name),
                                        ),
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(8.))
                                    .gap_y(px(4.))
                                    .fs_sm()
                                    .medium()
                                    .text_color(white().opacity(0.75))
                                    .child(stat)
                                    .when_some(year, |this, year| {
                                        this.child(
                                            div().text_color(white().opacity(0.45)).child("·"),
                                        )
                                        .child(format!("{} {year}", t("Released")))
                                    }),
                            ),
                    ),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let chips = (!self.creators.is_empty()).then(|| {
            let mut chips = vec![FilterChip::all("users", t("All users"))];
            for creator in &self.creators {
                let image = creator
                    .image
                    .as_deref()
                    .and_then(|image| AppState::api(cx).map(|api| api.resolve(image)));
                chips.push(FilterChip::user(
                    creator.id.clone(),
                    user_display_name(creator.display_name.as_deref(), &creator.username),
                    &creator.id,
                    image.as_deref(),
                    cx,
                ));
            }
            filter_chip_rail(
                "game-creators",
                &self.chip_scroll,
                chips,
                self.creator.as_deref(),
                {
                    let page = cx.entity().downgrade();
                    move |creator, _, cx| {
                        page.update(cx, |this, cx| this.set_creator(creator, cx))
                            .ok();
                    }
                },
                cx,
            )
        });
        let page = cx.entity().downgrade();
        let media_menu = sort_menu(
            "game-media",
            self.media,
            &media_options(),
            self.media_open.is_open(),
            cx.listener(|this, _, _, cx| {
                this.media_open.toggle();
                cx.notify();
            }),
            {
                let page = page.clone();
                move |media, _, cx| {
                    page.update(cx, |this, cx| this.set_media(media, cx)).ok();
                }
            },
            {
                let page = page.clone();
                move |_, cx| {
                    page.update(cx, |this, cx| {
                        this.media_open.dismiss();
                        cx.notify();
                    })
                    .ok();
                }
            },
            cx,
        )
        .into_any_element();
        let sort_menu = sort_menu(
            "game-sort",
            self.sort,
            &sort_options(),
            self.sort_open.is_open(),
            cx.listener(|this, _, _, cx| {
                this.sort_open.toggle();
                cx.notify();
            }),
            {
                let page = page.clone();
                move |sort, _, cx| {
                    page.update(cx, |this, cx| this.set_sort(sort, cx)).ok();
                }
            },
            move |_, cx| {
                page.update(cx, |this, cx| {
                    this.sort_open.dismiss();
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
        .into_any_element();
        toolbar(
            div()
                .flex()
                .w_full()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .children(chips)
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .child(media_menu)
                        .child(sort_menu),
                ),
            cx,
        )
    }

    /// `FeedSection`: the game's clips with infinite scroll.
    fn render_feed(&self, game: &Game, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let feed = &self.feed;
        let body: AnyElement = if feed.loading && feed.rows.is_empty() {
            loading_state(cx).into_any_element()
        } else if feed.rows.is_empty() && feed.error.is_some() {
            load_error(
                t("Couldn't load feed"),
                cx.listener(|this, _, _, cx| this.reload_feed(false, cx)),
                cx,
            )
            .into_any_element()
        } else if feed.rows.is_empty() {
            let seed = format!(
                "feed-game:{}{}:{}:{}-empty",
                game.id,
                self.creator
                    .as_deref()
                    .map(|creator| format!(":{creator}"))
                    .unwrap_or_default(),
                self.media.as_str(),
                self.sort.as_str()
            );
            let title = match self.media {
                MediaFilter::Image => t("No screenshots yet"),
                MediaFilter::All => t("No posts yet"),
                MediaFilter::Video => t("No clips in this game yet"),
            };
            content_empty_state(
                &seed,
                title,
                Some(t("Be the first to post one.")),
                EmptySize::Lg,
                cx,
            )
            .into_any_element()
        } else {
            div()
                .w_full()
                .when(feed.stale, |this| this.opacity(0.7))
                .child(clip_grid(&feed.rows, opener(feed.rows.clone()), window, cx))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .px(px(CONTENT_PADDING))
            .child(body)
            .children(sentinel(
                feed,
                cx.listener(|this, _, _, cx| {
                    if let Some(request) = this.feed.retry() {
                        this.fetch_feed(request, cx);
                    }
                    cx.notify();
                }),
                cx,
            ))
    }
}

/// `MediaFilterControl`'s options.
fn media_options() -> Vec<SortOption<MediaFilter>> {
    vec![
        SortOption {
            key: MediaFilter::All,
            label: t("All media"),
            icon: "layers",
        },
        SortOption {
            key: MediaFilter::Video,
            label: t("Clips"),
            icon: "clapperboard",
        },
        SortOption {
            key: MediaFilter::Image,
            label: t("Screenshots"),
            icon: "image",
        },
    ]
}

impl Render for GamePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH;
        let game = match &self.game {
            GameState::NotFound => {
                return div()
                    .size_full()
                    .px(px(CONTENT_PADDING))
                    .child(route_not_found(
                        t("Game not found"),
                        t("This game doesn't exist."),
                        cx,
                    ))
                    .into_any_element();
            }
            GameState::Ready(game) => Some(game.as_ref().clone()),
            GameState::Loading | GameState::Failed => None,
        };
        if game.is_some()
            && !self.feed.rows.is_empty()
            && near_end(&self.scroll)
            && let Some(request) = self.feed.next()
        {
            self.fetch_feed(request, cx);
        }
        let show_toolbar = game.is_some() && self.creator_count != Some(0);
        let pin = show_toolbar && pinned(&self.scroll, TOOLBAR_INDEX);
        let toolbar = show_toolbar.then(|| self.render_toolbar(cx));
        let (in_flow, overlay) = match toolbar {
            Some(toolbar) if pin => (Some(div().h(px(48.)).flex_none()), Some(toolbar)),
            Some(toolbar) => (Some(toolbar), None),
            None => (None, None),
        };
        let content = div()
            .id("game-scroll")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .smooth_scroll(&self.scroll)
            .pb(px(CONTENT_PADDING));
        let content = match (&game, &self.game) {
            (Some(game), _) => content
                .child(self.render_hero(game, width, cx))
                .children(in_flow)
                .child(self.render_feed(game, window, cx)),
            (None, GameState::Failed) => content.child(load_error(
                t("Couldn't load this game"),
                cx.listener(|this, _, _, cx| this.load_game(cx)),
                cx,
            )),
            (None, _) => content.child(
                div()
                    .flex()
                    .w_full()
                    .h(px(banner_height(width)))
                    .items_center()
                    .justify_center()
                    .child(spinner(24., p.foreground_faint)),
            ),
        };
        div()
            .relative()
            .size_full()
            .child(content)
            .when_some(overlay, |this, toolbar| {
                this.child(div().absolute().top_0().left_0().right_0().child(toolbar))
            })
            .into_any_element()
    }
}
