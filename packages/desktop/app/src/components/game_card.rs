//! `GameCard` and `GamesGrid`: the wide banner cards that link to a game,
//! on the games page and a profile's games tab.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::Game;
use crate::app::AppState;
use crate::components::clip_card::{auto_fill_columns, content_width};
use crate::components::media::{media_placeholder, scrim};
use crate::i18n::t;
use crate::ui::{RADIUS_LG, TextScale};

/// `UNCATEGORISED_GAME_ID`: the server's collection of clips without a game.
const UNCATEGORISED_GAME_ID: &str = "00000000-0000-4000-8000-000000000000";

/// `gameDisplayName`: the name, translated for the uncategorised collection.
pub fn game_display_name(game: &Game) -> SharedString {
    if game.id == UNCATEGORISED_GAME_ID {
        t("Uncategorised")
    } else {
        game.name.clone().into()
    }
}

/// `GamesGrid`: one column on narrow windows, then as many 320 px (380 px
/// from the `xl` breakpoint) columns as fit, 16 px apart.
pub fn games_grid(cards: Vec<AnyElement>, window: &Window) -> Div {
    let viewport = f32::from(window.viewport_size().width);
    let columns = match viewport {
        width if width < 768. => 1,
        width if width < 1280. => auto_fill_columns(content_width(window), 320., 16.),
        _ => auto_fill_columns(content_width(window), 380., 16.),
    };
    div()
        .grid()
        .grid_cols(columns as u16)
        .gap(px(16.))
        .w_full()
        .children(cards)
}

/// `GameCard`: the game's hero under a dark fade, with its logo, or its
/// name when it has none, centered. A click runs `on_click`.
pub fn game_card(
    game: &Game,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> AnyElement {
    let api = AppState::api(cx);
    let resolve = |url: &Option<String>| {
        url.as_deref()
            .and_then(|url| api.as_ref().map(|api| api.resolve(url)))
    };
    let hero = resolve(&game.hero_url).and_then(|url| crate::images::remote(&url, cx));
    let logo = resolve(&game.logo_url).and_then(|url| crate::images::remote(&url, cx));
    let seed = if game.slug.is_empty() {
        &game.id
    } else {
        &game.slug
    };
    div()
        .id(SharedString::from(format!("game-card-{}", game.id)))
        .relative()
        .w_full()
        .aspect_ratio(16. / 5.)
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .cursor_pointer()
        .on_click(on_click)
        .map(|this| match hero {
            Some(image) => this.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(RADIUS_LG))
                    .object_fit(ObjectFit::Cover),
            ),
            None => this.child(media_placeholder(
                seed,
                game.hero_blur_hash
                    .as_deref()
                    .or(game.grid_blur_hash.as_deref()),
                RADIUS_LG,
                cx,
            )),
        })
        .child(
            scrim(0.7, 0.25, 0.15)
                .absolute()
                .inset_0()
                .rounded(px(RADIUS_LG)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .map(|this| match logo {
                    Some(image) => this.child(
                        img(image)
                            .h(px(56.))
                            .max_w(relative(0.8))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None => this.child(
                        div()
                            .px(px(8.))
                            .text_center()
                            .line_clamp(2)
                            .fs_xl()
                            .semibold()
                            .text_color(white())
                            .child(game_display_name(game)),
                    ),
                }),
        )
        .into_any_element()
}
