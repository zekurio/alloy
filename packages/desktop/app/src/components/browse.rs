//! Pieces the game, profile, and tag pages share: the filter chip rail with
//! its game and creator chips, the pinned toolbar, and the not-found state.

use std::rc::Rc;

use gpui_kit::*;

use crate::components::clip_card::game_label_icon;
use crate::components::toolbar::chip_rail;
use crate::i18n::t;
use crate::router::Route;
use crate::shell::{self, GoBack};
use crate::theme::ActivePalette;
use crate::ui::{Button, TextScale, avatar, chip, icon};

/// One chip of a [`filter_chip_rail`]; `key` is `None` for the "All" chip.
pub struct FilterChip {
    pub key: Option<String>,
    pub icon: AnyElement,
    pub label: SharedString,
}

impl FilterChip {
    /// The leading "All …" chip with a lucide icon.
    pub fn all(icon_name: &str, label: SharedString) -> Self {
        Self {
            key: None,
            icon: icon(icon_name).size(px(16.)).into_any_element(),
            label,
        }
    }

    /// A game's chip, with its icon (`GameIcon`).
    pub fn game(key: String, label: String, icon_url: Option<&str>, cx: &mut App) -> Self {
        let color = cx.palette().foreground_faint;
        Self {
            key: Some(key),
            icon: game_label_icon(icon_url, 16., color, cx).into_any_element(),
            label: label.into(),
        }
    }

    /// A user's chip, with their 20 px avatar.
    pub fn user(key: String, label: String, seed: &str, image: Option<&str>, cx: &mut App) -> Self {
        Self {
            key: Some(key),
            icon: avatar(seed, image, 20., cx).into_any_element(),
            label: label.into(),
        }
    }
}

/// `FilterChipRail`: chips for one filter, the active one highlighted;
/// picking one runs `on_select` with its key.
pub fn filter_chip_rail(
    id: &'static str,
    scroll: &ScrollHandle,
    chips: Vec<FilterChip>,
    active: Option<&str>,
    on_select: impl Fn(Option<String>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let on_select = Rc::new(on_select);
    let chips = chips
        .into_iter()
        .map(|item| {
            let on_select = on_select.clone();
            let element_id =
                SharedString::from(format!("{id}-{}", item.key.as_deref().unwrap_or("all")));
            chip(element_id, item.key.as_deref() == active, cx)
                .child(item.icon)
                .child(item.label)
                .on_click(move |_, window, cx| on_select(item.key.clone(), window, cx))
                .into_any_element()
        })
        .collect();
    chip_rail(id, scroll, chips).into_any_element()
}

/// `displayName`: a user's display name, else their handle.
pub fn user_display_name(display_name: Option<&str>, username: &str) -> String {
    display_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(username.trim())
        .to_owned()
}

/// Whether the child at `index` of the scroll region has reached its top
/// edge, so the page pins its toolbar there (`PageToolbar`'s `sticky top-0`).
pub fn pinned(scroll: &ScrollHandle, index: usize) -> bool {
    scroll
        .bounds_for_item(index)
        .is_some_and(|item| item.top() + scroll.offset().y <= scroll.bounds().top())
}

/// `RouteNotFoundState` (panel variant): what is missing, with ways out.
pub fn route_not_found(title: SharedString, description: SharedString, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .w_full()
        .min_h_full()
        .items_center()
        .justify_center()
        .py(px(64.))
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(16.))
                .w_full()
                .max_w(px(448.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .fs_lg()
                                .semibold()
                                .text_color(p.foreground)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(21.))
                                .text_color(p.foreground_muted)
                                .child(description),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("not-found-home")
                                .outline()
                                .icon("house")
                                .label(t("Go home"))
                                .on_click(|_, window, cx| shell::navigate(Route::Home, window, cx)),
                        )
                        .child(
                            Button::new("not-found-back")
                                .ghost()
                                .icon("arrow-left")
                                .label(t("Go back"))
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(GoBack), cx)
                                }),
                        ),
                ),
        )
}
