//! Page toolbars (`PageToolbar`), the scrolling chip rail
//! (`FilterChipRail`), and the sort dropdown (`SortDropdown`).

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::FeedSort;
use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::menu::{Menu, MenuEntry};
use crate::ui::{CONTENT_PADDING, RADIUS_LG, TextScale, icon};

/// The fixed-height row of filter and sort controls above a page's content.
pub fn toolbar(content: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .min_h(px(48.))
        .w_full()
        .min_w_0()
        .px(px(CONTENT_PADDING))
        .py_2()
        .bg(cx.palette().background)
        .child(content)
}

/// A row of chips 8px apart that pans sideways when it overflows
/// (`FilterCarousel`).
pub fn chip_rail(
    id: &'static str,
    scroll: &ScrollHandle,
    chips: Vec<AnyElement>,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .overflow_x_scroll()
        .track_scroll(scroll)
        .children(chips)
}

#[derive(Clone)]
pub struct SortOption<K> {
    pub key: K,
    pub label: SharedString,
    pub icon: &'static str,
}

/// The feed sorts, in the web app's order (`CLIP_SORT_OPTIONS`).
pub fn sort_options() -> Vec<SortOption<FeedSort>> {
    vec![
        SortOption {
            key: FeedSort::Recent,
            label: t("Recent"),
            icon: "clock-3",
        },
        SortOption {
            key: FeedSort::Recommended,
            label: t("Recommended"),
            icon: "sparkles",
        },
        SortOption {
            key: FeedSort::Top,
            label: t("Top"),
            icon: "trophy",
        },
    ]
}

/// The compact chip trigger for a toolbar dropdown (`ToolbarChipTrigger`).
pub fn toolbar_chip_trigger(
    id: impl Into<ElementId>,
    icon_name: &str,
    label: SharedString,
    open: bool,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette();
    let hover_border = p.border;
    let hover_bg = p.surface_raised.opacity(0.6);
    let hover_fg = p.foreground;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .max_w(px(160.))
        .px(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .fs_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .map(|this| {
            if open {
                this.border_color(hover_border)
                    .bg(hover_bg)
                    .text_color(hover_fg)
            } else {
                this.border_color(transparent_black())
                    .text_color(p.foreground_muted)
                    .hover(move |style| {
                        style
                            .border_color(hover_border)
                            .bg(hover_bg)
                            .text_color(hover_fg)
                    })
            }
        })
        .child(icon(icon_name).size(px(16.)))
        .child(div().min_w_0().flex_1().truncate().child(label))
        .child(icon("chevron-down").size(px(14.)))
}

/// The sort dropdown: a chip trigger with a checked list of options.
#[allow(clippy::too_many_arguments)]
pub fn sort_menu<K: Copy + PartialEq + 'static>(
    id: &'static str,
    value: K,
    options: &[SortOption<K>],
    open: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_select: impl Fn(K, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let current = options
        .iter()
        .find(|option| option.key == value)
        .or(options.first())
        .cloned();
    let on_select = Rc::new(on_select);
    div()
        .relative()
        .flex_none()
        .child(
            toolbar_chip_trigger(
                id,
                current
                    .as_ref()
                    .map(|option| option.icon)
                    .unwrap_or("clock-3"),
                current.map(|option| option.label).unwrap_or_default(),
                open,
                cx,
            )
            .on_click(on_toggle),
        )
        .when(open, |this| {
            this.child(
                Menu::new(SharedString::from(format!("{id}-menu")), on_dismiss)
                    .blur()
                    .min_width(160.)
                    .offset(6.)
                    .entries(options.iter().map(|option| {
                        let key = option.key;
                        let on_select = on_select.clone();
                        MenuEntry::item(
                            SharedString::from(format!("{id}-{}", option.label)),
                            option.label.clone(),
                            move |window, cx| on_select(key, window, cx),
                        )
                        .icon(option.icon)
                        .checked(option.key == value)
                    })),
            )
        })
}
