//! `@alloy/ui`'s `ClipCard` and the web app's `ClipGrid`: the cards every
//! clip list shows, in the default, gallery (screenshots), and compact
//! (sidebar) variants.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::{Clip, ThumbWidth};
use crate::app::AppState;
use crate::format;
use crate::i18n::{t, tp};
use crate::router::{ProfileTab, Route};
use crate::shell::navigate;
use crate::theme::ActivePalette;
use crate::ui::{
    RADIUS_MD, RADIUS_SM, TextScale, avatar, avatar_colors, icon_sized, meta_separator,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CardVariant {
    #[default]
    Default,
    Compact,
}

pub type OpenClip = Rc<dyn Fn(&Clip, &mut Window, &mut App)>;

/// A game's icon, or a faint gamepad when it has none (`GameIcon`).
pub fn game_label_icon(url: Option<&str>, size: f32, color: Hsla, cx: &mut App) -> Div {
    let loaded = url
        .and_then(|url| AppState::api(cx).map(|api| api.resolve(url)))
        .and_then(|url| crate::images::remote(&url, cx));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(RADIUS_SM))
        .overflow_hidden()
        .map(|this| match loaded {
            Some(image) => this.child(
                img(image)
                    .size_full()
                    .rounded(px(RADIUS_SM))
                    .object_fit(ObjectFit::Contain),
            ),
            None => this.child(icon_sized("gamepad-2", size, color)),
        })
}

/// The still for a clip: its thumbnail over its blurhash, or the pastel
/// gradient while neither is available.
pub fn clip_thumb(clip: &Clip, width: ThumbWidth, cx: &mut App) -> Div {
    let api = AppState::api(cx);
    let url = clip
        .thumb_key
        .as_ref()
        .and(api.as_ref())
        .map(|api| api.clip_thumbnail_url(clip, width));
    let loaded = url
        .as_deref()
        .and_then(|url| crate::images::remote(url, cx));
    let blur = clip
        .thumb_blur_hash
        .as_deref()
        .and_then(|hash| crate::images::blurhash(hash, cx));
    let seed = clip.game_id.clone().unwrap_or_else(|| clip.id.clone());
    let (from, _) = avatar_colors(&seed);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .rounded(px(RADIUS_MD))
        .map(|this| match (loaded, blur) {
            (Some(image), _) => this.child(
                img(image)
                    .size_full()
                    .rounded(px(RADIUS_MD))
                    .object_fit(ObjectFit::Contain),
            ),
            (None, Some(blur)) => this.child(
                img(blur)
                    .size_full()
                    .rounded(px(RADIUS_MD))
                    .object_fit(ObjectFit::Fill),
            ),
            (None, None) => this.bg(from.opacity(0.5)),
        })
}

pub fn author_route(clip: &Clip) -> Route {
    Route::Profile {
        username: clip.author_username.clone(),
        tab: ProfileTab::Clips,
    }
}

pub fn game_route(clip: &Clip) -> Option<Route> {
    clip.game_ref.as_ref().map(|game| Route::Game {
        slug: game.slug.clone(),
        media: if clip.is_image() {
            crate::api::MediaFilter::Image
        } else {
            crate::api::MediaFilter::Video
        },
    })
}

/// `GameLabel`: the game's icon and name, linking to its page. `hover_color`
/// is the compact card's accent on hover.
fn game_label(
    clip: &Clip,
    color: Hsla,
    hover_color: Option<Hsla>,
    icon_color: Hsla,
    cx: &mut App,
) -> Option<AnyElement> {
    let name: SharedString = clip.game_name()?.to_owned().into();
    let icon_url = clip
        .game_ref
        .as_ref()
        .and_then(|game| game.icon_url.clone().or(game.logo_url.clone()));
    let route = game_route(clip);
    Some(
        div()
            .id(SharedString::from(format!("game-{}", clip.id)))
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_color(color)
            .when_some(route, |this, route| {
                this.cursor_pointer()
                    .hover(move |style| {
                        let style = style.underline();
                        match hover_color {
                            Some(color) => style.text_color(color),
                            None => style,
                        }
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        navigate(route.clone(), window, cx)
                    })
            })
            .child(game_label_icon(icon_url.as_deref(), 14., icon_color, cx))
            .child(div().truncate().child(name))
            .into_any_element(),
    )
}

/// `AuthorLabel`: the author's name, linking to their profile.
fn author_label(clip: &Clip, id: &str, color: Hsla) -> Stateful<Div> {
    let route = author_route(clip);
    div()
        .id(SharedString::from(format!("{id}-{}", clip.id)))
        .min_w_0()
        .truncate()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .cursor_pointer()
        .hover(|style| style.underline())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            navigate(route.clone(), window, cx)
        })
        .child(clip.author_name().to_owned())
}

fn stats(clip: &Clip) -> (SharedString, String) {
    let views = format!(
        "{} {}",
        format::count(clip.view_count),
        tp(clip.view_count, "view", "views", &[])
    );
    (views.into(), format::relative_time(clip.posted_at()))
}

pub fn clip_card(clip: &Clip, variant: CardVariant, on_open: OpenClip, cx: &mut App) -> AnyElement {
    match variant {
        CardVariant::Default => default_card(clip, on_open, cx),
        CardVariant::Compact => compact_card(clip, on_open, cx),
    }
}

fn default_card(clip: &Clip, on_open: OpenClip, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let api = AppState::api(cx);
    let author_image = clip
        .author_image
        .as_deref()
        .and_then(|image| api.as_ref().map(|api| api.resolve(image)));
    let (views, posted) = stats(clip);
    let open_thumb = on_open.clone();
    let open_title = on_open;
    let thumb_clip = clip.clone();
    let title_clip = clip.clone();
    let author = author_route(clip);
    let game = game_label(clip, p.accent, None, p.foreground_faint, cx);
    div()
        .id(SharedString::from(format!("clip-{}", clip.id)))
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w_0()
        .child(
            div()
                .id(SharedString::from(format!("thumb-{}", clip.id)))
                .relative()
                .w_full()
                .aspect_ratio(16. / 9.)
                .cursor_pointer()
                .on_click(move |_, window, cx| open_thumb(&thumb_clip, window, cx))
                .child(clip_thumb(clip, ThumbWidth::W640, cx)),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .min_w_0()
                .child(
                    div()
                        .id(SharedString::from(format!("avatar-{}", clip.id)))
                        .mt(px(2.))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| navigate(author.clone(), window, cx))
                        .child(avatar(&clip.author_id, author_image.as_deref(), 36., cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .id(SharedString::from(format!("title-{}", clip.id)))
                                .truncate()
                                .fs_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .hover(|style| style.underline())
                                .on_click(move |_, window, cx| open_title(&title_clip, window, cx))
                                .child(clip.title.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.))
                                .fs_base()
                                .text_color(p.foreground_dim)
                                .child(author_label(clip, "author", p.foreground_muted).flex_none())
                                .when_some(game, |this, game| {
                                    this.child(meta_separator(p.foreground_faint)).child(game)
                                }),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(p.foreground_faint)
                                .child(div().flex_none().child(views))
                                .when(!posted.is_empty(), |this| {
                                    this.child(meta_separator(p.foreground_faint))
                                        .child(div().flex_none().child(posted))
                                }),
                        ),
                ),
        )
        .into_any_element()
}

fn gallery_card(clip: &Clip, on_open: OpenClip, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let api = AppState::api(cx);
    let author_image = clip
        .author_image
        .as_deref()
        .and_then(|image| api.as_ref().map(|api| api.resolve(image)));
    let (views, posted) = stats(clip);
    let group: SharedString = format!("gallery-{}", clip.id).into();
    let open_clip = clip.clone();
    let game = game_label(clip, white().opacity(0.85), None, white().opacity(0.7), cx);
    let author = author_route(clip);
    div()
        .id(SharedString::from(format!("clip-{}", clip.id)))
        .group(group.clone())
        .relative()
        .w_full()
        .aspect_ratio(clip.aspect_ratio())
        .rounded(px(RADIUS_MD))
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_open(&open_clip, window, cx))
        .child(clip_thumb(clip, ThumbWidth::W640, cx))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .pt(px(40.))
                .pb_3()
                .text_color(white())
                .bg(linear_gradient(
                    0.,
                    linear_color_stop(black().opacity(0.95), 0.),
                    linear_color_stop(black().opacity(0.), 1.),
                ))
                .invisible()
                .group_hover(group, |style| style.visible())
                .child(
                    div()
                        .id(SharedString::from(format!("gallery-title-{}", clip.id)))
                        .truncate()
                        .fs_sm()
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|style| style.underline())
                        .child(clip.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .fs_xs()
                        .child(
                            div()
                                .id(SharedString::from(format!("gallery-author-{}", clip.id)))
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.))
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    navigate(author.clone(), window, cx)
                                })
                                .child(avatar(&clip.author_id, author_image.as_deref(), 20., cx))
                                .child(author_label(
                                    clip,
                                    "gallery-author-name",
                                    white().opacity(0.85),
                                )),
                        )
                        .when_some(game, |this, game| {
                            this.child(meta_separator(white().opacity(0.5))).child(game)
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .fs_xs()
                        .text_color(white().opacity(0.7))
                        .child(views)
                        .when(!posted.is_empty(), |this| {
                            this.child(meta_separator(white().opacity(0.7)))
                                .child(posted)
                        }),
                ),
        )
        .when(false, |this| this.bg(p.background))
        .into_any_element()
}

fn compact_card(clip: &Clip, on_open: OpenClip, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let api = AppState::api(cx);
    let author_image = clip
        .author_image
        .as_deref()
        .and_then(|image| api.as_ref().map(|api| api.resolve(image)));
    let (views, posted) = stats(clip);
    let open_thumb = on_open.clone();
    let open_title = on_open;
    let thumb_clip = clip.clone();
    let title_clip = clip.clone();
    let author = author_route(clip);
    let game = game_label(
        clip,
        p.foreground_muted,
        Some(p.accent),
        p.foreground_faint,
        cx,
    );
    div()
        .id(SharedString::from(format!("clip-{}", clip.id)))
        .flex()
        .gap_3()
        .min_w_0()
        .child(
            div()
                .id(SharedString::from(format!("thumb-{}", clip.id)))
                .relative()
                .flex_none()
                .w(px(112.))
                .aspect_ratio(16. / 9.)
                .cursor_pointer()
                .on_click(move |_, window, cx| open_thumb(&thumb_clip, window, cx))
                .child(clip_thumb(clip, ThumbWidth::W320, cx)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .justify_between()
                .child(
                    div()
                        .id(SharedString::from(format!("title-{}", clip.id)))
                        .truncate()
                        .fs_sm()
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.foreground)
                        .cursor_pointer()
                        .hover(|style| style.underline())
                        .on_click(move |_, window, cx| open_title(&title_clip, window, cx))
                        .child(clip.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .fs_xs()
                        .line_height(px(20.))
                        .child(
                            div()
                                .id(SharedString::from(format!("avatar-{}", clip.id)))
                                .flex_none()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| navigate(author.clone(), window, cx))
                                .child(avatar(&clip.author_id, author_image.as_deref(), 20., cx)),
                        )
                        .child(author_label(clip, "author", p.foreground_muted))
                        .when_some(game, |this, game| {
                            this.child(meta_separator(p.foreground_faint)).child(game)
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .fs_xs()
                        .text_color(p.foreground_dim)
                        .child(views)
                        .when(!posted.is_empty(), |this| {
                            this.child(meta_separator(p.foreground_dim)).child(posted)
                        }),
                ),
        )
        .into_any_element()
}

/// Columns of at least `min` px across `width`, as CSS's
/// `repeat(auto-fill, minmax(min, 1fr))` lays them out.
pub fn auto_fill_columns(width: f32, min: f32, gap: f32) -> usize {
    (((width + gap) / (min + gap)).floor() as usize).max(1)
}

/// The width the page area gives its content: the window minus the rail and
/// the shell's padding.
pub fn content_width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width)
        - crate::ui::RAIL_WIDTH
        - 2. * crate::ui::CONTENT_PADDING
}

/// `ClipGrid`: a grid of default cards, or a masonry of gallery cards when
/// the list holds screenshots.
pub fn clip_grid(clips: &[Clip], on_open: OpenClip, window: &Window, cx: &mut App) -> AnyElement {
    let width = content_width(window);
    let masonry = clips.iter().any(Clip::is_image);
    if masonry {
        let gap = 8.;
        let columns = auto_fill_columns(width, 260., gap);
        let column_width = (width - gap * (columns as f32 - 1.)) / columns as f32;
        // Balanced like CSS columns: fill each column in order up to an even
        // share of the total height.
        let heights: Vec<f32> = clips
            .iter()
            .map(|clip| column_width / clip.aspect_ratio())
            .collect();
        let total: f32 = heights.iter().sum::<f32>() + gap * clips.len() as f32;
        let target = total / columns as f32;
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); columns];
        let mut column = 0;
        let mut filled = 0.;
        for (index, height) in heights.iter().enumerate() {
            if filled > 0. && filled + height / 2. > target && column + 1 < columns {
                column += 1;
                filled = 0.;
            }
            buckets[column].push(index);
            filled += height + gap;
        }
        return div()
            .flex()
            .gap(px(gap))
            .w_full()
            .children(buckets.into_iter().map(|indices| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(gap))
                    .flex_1()
                    .min_w_0()
                    .children(
                        indices
                            .into_iter()
                            .map(|index| gallery_card(&clips[index], on_open.clone(), cx)),
                    )
            }))
            .into_any_element();
    }
    let columns = auto_fill_columns(width, 380., 16.);
    div()
        .grid()
        .grid_cols(columns as u16)
        .gap_x(px(16.))
        .gap_y(px(24.))
        .w_full()
        .children(
            clips
                .iter()
                .map(|clip| default_card(clip, on_open.clone(), cx)),
        )
        .into_any_element()
}

/// The page's loading spinner (`LoadingState`).
pub fn loading_state(cx: &App) -> Div {
    div()
        .flex()
        .w_full()
        .items_center()
        .justify_center()
        .py(px(64.))
        .child(crate::ui::spinner(20., cx.palette().foreground_faint))
}

/// A load failure with a retry button (`LoadErrorState`).
pub fn load_error(
    title: SharedString,
    on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    crate::ui::empty_state_with(
        "circle-alert",
        title,
        None,
        Some(
            crate::ui::Button::new("retry")
                .outline()
                .small()
                .icon("refresh-ccw")
                .label(t("Try again"))
                .on_click(on_retry)
                .into_any_element(),
        ),
        crate::ui::EmptySize::Lg,
        cx,
    )
}
