//! The games grid (`GamesPageInner`, `GamesSection`): every game with public
//! posts, as banner cards linking to the game's page.

use gpui_kit::*;

use crate::api::{Game, MediaFilter};
use crate::app::AppState;
use crate::components::clip_card::{load_error, loading_state};
use crate::components::game_card::{game_card, games_grid};
use crate::i18n::t;
use crate::router::Route;
use crate::runtime;
use crate::shell::navigate;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{CONTENT_PADDING, EmptySize, content_empty_state};

pub struct GamesPage {
    games: Option<Vec<Game>>,
    error: bool,
}

impl GamesPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            games: None,
            error: false,
        };
        // Game and clip changes elsewhere refetch the list behind the cards
        // on screen (`invalidateGameQueries`).
        cx.observe_global::<crate::pages::GamesRevision>(|this, cx| this.load(cx))
            .detach();
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.error = false;
        let Some(api) = AppState::api(cx) else { return };
        // The web lists every media kind, up to the server's 100 rows.
        let task = runtime::io(async move { api.games(MediaFilter::All, 100, 0).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(games) => this.games = Some(games),
                    Err(error) => {
                        log::warn!("Couldn't load games: {error:#}");
                        this.error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for GamesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match &self.games {
            Some(games) if games.is_empty() => content_empty_state(
                "games-empty",
                t("No games yet"),
                Some(t("Upload a clip and pick a game to seed this list.")),
                EmptySize::Lg,
                cx,
            )
            .into_any_element(),
            Some(games) => {
                let cards = games
                    .iter()
                    .map(|game| {
                        let route = Route::Game {
                            slug: game.slug.clone(),
                            media: MediaFilter::Video,
                        };
                        game_card(
                            game,
                            move |_, window, cx| navigate(route.clone(), window, cx),
                            cx,
                        )
                    })
                    .collect();
                games_grid(cards, window).into_any_element()
            }
            None if self.error => load_error(
                t("Couldn't load games"),
                cx.listener(|this, _, _, cx| this.load(cx)),
                cx,
            )
            .into_any_element(),
            None => loading_state(cx).into_any_element(),
        };
        div()
            .id("games-scroll")
            .size_full()
            .overflow_y_scroll()
            .smooth_scroll(None)
            .p(px(CONTENT_PADDING))
            .child(body)
    }
}
