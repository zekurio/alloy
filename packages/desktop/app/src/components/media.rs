//! Placeholders behind media while it loads (`MediaPlaceholder`,
//! `Skeleton`), the pastel gradients the web paints there, and the banner
//! height pages with a hero share.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::stable_hue;
use crate::theme::{ActivePalette, color};

/// `APP_BANNER_HEIGHT_CLASS`: a 4:1 banner, 96–375 px tall.
pub fn banner_height(width: f32) -> f32 {
    (width / 4.).clamp(96., 375.)
}

/// `PROFILE_PAGE_BANNER_HEIGHT_CLASS`: a 4:1 banner capped at the 375 px upload
/// height so wider windows center the whole upload over a blurred backdrop.
pub fn profile_banner_height(width: f32) -> f32 {
    (width / 4.).clamp(0., 375.)
}

fn oklch(lightness: f32, chroma: f32, hue: u32) -> Hsla {
    color::color_or(
        &format!("oklch({lightness} {chroma} {})", hue % 360),
        "#888",
    )
    .hsla()
}

/// Three color stops along `angle`, the middle one at `middle`. GPUI
/// gradients take two stops, so the outer stops fade over a solid middle.
fn three_stops(angle: f32, stops: [Hsla; 3], middle: f32) -> Div {
    let [from, via, to] = stops;
    div()
        .absolute()
        .inset_0()
        .bg(via)
        .child(div().absolute().inset_0().bg(linear_gradient(
            angle,
            linear_color_stop(from, 0.),
            linear_color_stop(from.opacity(0.), middle),
        )))
        .child(div().absolute().inset_0().bg(linear_gradient(
            angle,
            linear_color_stop(to.opacity(0.), middle),
            linear_color_stop(to, 1.),
        )))
}

/// `pastelBannerGradient`: the backdrop of a profile without a banner.
pub fn banner_gradient(seed: &str) -> Div {
    let hue = stable_hue(if seed.is_empty() { "banner" } else { seed });
    three_stops(
        135.,
        [
            oklch(0.78, 0.075, hue),
            oklch(0.55, 0.06, hue + 38),
            oklch(0.34, 0.04, hue + 92),
        ],
        0.58,
    )
}

/// `MediaPlaceholder`: the media's blurhash stretched over its frame, or the
/// pastel gradient for `seed` without one. The web's gradient is radial from
/// the top left; this is the closest linear one.
pub fn media_placeholder(seed: &str, blurhash: Option<&str>, radius: f32, cx: &mut App) -> Div {
    let blur = blurhash.and_then(|hash| crate::images::blurhash(hash, cx));
    let hue = stable_hue(if seed.is_empty() { "media" } else { seed });
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .map(|this| match blur {
            Some(image) => this.child(
                img(image)
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(ObjectFit::Fill),
            ),
            None => this.child(three_stops(
                135.,
                [
                    oklch(0.78, 0.075, hue),
                    oklch(0.58, 0.06, hue + 42),
                    oklch(0.36, 0.04, hue + 86),
                ],
                0.58,
            )),
        })
}

/// A black fade from `bottom` opacity through `middle` (halfway up) to `top`
/// (`bg-gradient-to-t from-black/x via-black/y to-black/z`).
pub fn scrim(bottom: f32, middle: f32, top: f32) -> Div {
    let half = |from: f32, to: f32| {
        div().flex_1().bg(linear_gradient(
            0.,
            linear_color_stop(black().opacity(from), 0.),
            linear_color_stop(black().opacity(to), 1.),
        ))
    };
    div()
        .flex()
        .flex_col()
        .child(half(middle, top))
        .child(half(bottom, middle))
}

/// `Skeleton`: a pulsing block standing in for text or media.
pub fn skeleton(
    id: impl Into<ElementId>,
    width: impl Into<Length>,
    height: f32,
    radius: f32,
    cx: &App,
) -> impl IntoElement {
    div()
        .flex_none()
        .w(width.into())
        .h(px(height))
        .rounded(px(radius))
        .bg(cx.palette().surface_raised)
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_secs(2)).repeat(),
            |this, delta| this.opacity(1. - 0.5 * (1. - (2. * delta - 1.).abs())),
        )
}
