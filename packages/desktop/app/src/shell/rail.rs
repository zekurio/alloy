//! The icon rail (`HomeSidebar`): primary navigation, with recording status
//! and updates at the bottom.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::t;
use crate::router::{Nav, Route};
use crate::theme::ActivePalette;
use crate::ui::{RADIUS_MD, icon};

fn rail_item(
    id: &'static str,
    icon_name: &'static str,
    label: SharedString,
    active: bool,
    route: Route,
    cx: &App,
) -> impl IntoElement {
    let p = cx.palette();
    let hover = p.foreground;
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.))
        .rounded(px(RADIUS_MD))
        .cursor_pointer()
        .map(|this| {
            if active {
                this.text_color(p.accent).child(
                    // The indicator sits in the rail's 6px right inset.
                    div()
                        .absolute()
                        .top(px(12.))
                        .right(px(-5.))
                        .h(px(16.))
                        .w(px(2.))
                        .bg(p.accent)
                        .shadow(vec![BoxShadow {
                            color: p.accent_glow,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(6.),
                            spread_radius: px(0.),
                            inset: false,
                        }]),
                )
            } else {
                this.text_color(p.foreground_muted)
                    .hover(move |style| style.text_color(hover))
            }
        })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .on_click(move |_, window, cx| super::navigate(route.clone(), window, cx))
        .child(icon(icon_name).size(px(24.)))
}

pub fn rail(active: Option<Nav>, cx: &mut App) -> impl IntoElement {
    let p = cx.palette().clone();
    div()
        .relative()
        .flex()
        .flex_col()
        .h_full()
        .w_full()
        .overflow_hidden()
        .border_r_1()
        .border_color(p.border)
        .bg(p.surface_sunken)
        .py_1()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .px(px(6.))
                .child(rail_item(
                    "nav-clips",
                    "clapperboard",
                    t("Clips"),
                    active == Some(Nav::Clips),
                    Route::Home,
                    cx,
                ))
                .child(rail_item(
                    "nav-screenshots",
                    "image",
                    t("Screenshots"),
                    active == Some(Nav::Screenshots),
                    Route::Screenshots,
                    cx,
                ))
                .child(rail_item(
                    "nav-games",
                    "gamepad",
                    t("Games"),
                    active == Some(Nav::Games),
                    Route::Games,
                    cx,
                ))
                .child(rail_item(
                    "nav-library",
                    "library",
                    t("Library"),
                    active == Some(Nav::Library),
                    Route::Library,
                    cx,
                )),
        )
        .child(
            div()
                .mt_auto()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .px(px(6.))
                .child(crate::recording::recording_status(cx))
                .child(crate::updater::update_pill(cx)),
        )
}
