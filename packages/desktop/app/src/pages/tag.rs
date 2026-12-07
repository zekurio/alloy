//! A hashtag's page (`TagsPageInner`): the tag's header and clip count, the
//! game filter and sort, and its clips with infinite scroll.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::{Clip, FeedSort, TagGames};
use crate::app::AppState;
use crate::components::browse::{FilterChip, filter_chip_rail, pinned};
use crate::components::clip_card::{clip_grid, load_error, loading_state};
use crate::components::media::skeleton;
use crate::components::metadata::sanitize_tag;
use crate::components::paged::{Page, Paged, Request, near_end, spawn_page};
use crate::components::toolbar::{SortOption, sort_menu, toolbar};
use crate::format;
use crate::i18n::{t, tf, tp};
use crate::pages::ClipsRevision;
use crate::pages::feed::opener;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::menu::Popup;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{
    Button, CONTENT_PADDING, EmptySize, RADIUS_LG, TextScale, empty_state_with, icon_sized, spinner,
};

const TAG_PAGE_LIMIT: u32 = 24;

/// The scroll region's children: the header, the toolbar, and the clips.
const TOOLBAR_INDEX: usize = 1;

pub struct TagPage {
    tag: String,
    sort: FeedSort,
    /// The game id the clips are narrowed to.
    game: Option<String>,
    summary: Option<TagGames>,
    clips: Paged<Clip>,
    sort_open: Popup,
    scroll: ScrollHandle,
    chip_scroll: ScrollHandle,
}

impl TagPage {
    pub fn new(tag: String, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            tag: sanitize_tag(&tag),
            sort: FeedSort::Top,
            game: None,
            summary: None,
            clips: Paged::default(),
            sort_open: Popup::default(),
            scroll: ScrollHandle::new(),
            chip_scroll: ScrollHandle::new(),
        };
        // Like the web's disabled queries, an empty tag stays loading.
        if !page.tag.is_empty() {
            page.load_summary(cx);
            let request = page.clips.restart(false);
            page.fetch_clips(request, cx);
        }
        cx.observe_global::<ClipsRevision>(|this, cx| this.refresh(cx))
            .detach();
        page
    }

    /// Clips changed elsewhere (`invalidateClipCaches`): refetches the count
    /// and the first page behind what is on screen.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.tag.is_empty() {
            self.load_summary(cx);
            let request = self.clips.refresh();
            self.fetch_clips(request, cx);
        }
    }

    fn load_summary(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let tag = self.tag.clone();
        let task = runtime::io(async move { api.tag_games(&tag).await });
        cx.spawn(async move |this, cx| match task.await {
            Ok(summary) => {
                this.update(cx, |this, cx| {
                    this.summary = Some(summary);
                    cx.notify();
                })
                .ok();
            }
            Err(error) => log::warn!("Couldn't load the tag summary: {error:#}"),
        })
        .detach();
    }

    fn fetch_clips(&mut self, request: Request, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let tag = self.tag.clone();
        let sort = self.sort;
        let game = self.game.clone();
        let cursor = request.cursor.clone();
        spawn_page(
            request,
            async move {
                let page = api
                    .tag_clips(&tag, sort, game, TAG_PAGE_LIMIT, cursor)
                    .await?;
                Ok(Page::from(page))
            },
            |this: &mut Self| &mut this.clips,
            cx,
        );
    }

    /// Starts the list over for new filters, keeping the old clips on
    /// screen until the new ones land (`keepPreviousData`).
    fn reload(&mut self, cx: &mut Context<Self>) {
        let request = self.clips.restart(true);
        self.fetch_clips(request, cx);
        cx.notify();
    }

    fn set_sort(&mut self, sort: FeedSort, cx: &mut Context<Self>) {
        self.sort_open.dismiss();
        if self.sort != sort {
            self.sort = sort;
            self.reload(cx);
        }
        cx.notify();
    }

    fn set_game(&mut self, game: Option<String>, cx: &mut Context<Self>) {
        if self.game != game {
            self.game = game;
            self.reload(cx);
        }
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.clips.retry() {
            self.fetch_clips(request, cx);
            cx.notify();
        }
    }

    /// `TagHeader`: the hash tile beside the tag and its clip count.
    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_none()
            .min_w_0()
            .items_center()
            .gap(px(16.))
            .py(px(12.))
            .mb(px(4.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(48.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface_raised)
                    .child(icon_sized("hash", 24., p.foreground_muted)),
            )
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(30.))
                            // `leading-tight` is 1.2 in Alloy's theme.
                            .line_height(px(36.))
                            .semibold()
                            .text_color(p.foreground)
                            .child(self.tag.clone()),
                    )
                    .map(|this| match &self.summary {
                        Some(summary) => this.child(
                            div()
                                .mt(px(2.))
                                .fs_sm()
                                .medium()
                                .text_color(p.foreground_muted)
                                .child(tf(
                                    "{count} {label}",
                                    &[
                                        ("count", &format::count(summary.clip_count)),
                                        ("label", &tp(summary.clip_count, "clip", "clips", &[])),
                                    ],
                                )),
                        ),
                        None => this.child(div().mt(px(4.)).child(skeleton(
                            "tag-count",
                            px(64.),
                            16.,
                            4.,
                            cx,
                        ))),
                    }),
            )
    }

    /// `TagFilterBar`: the game filter rail and the sort menu.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let rail = self
            .summary
            .as_ref()
            .filter(|summary| !summary.games.is_empty())
            .map(|summary| {
                let mut chips = vec![FilterChip::all("globe", t("All games"))];
                for game in &summary.games {
                    let icon_url = game
                        .icon_url
                        .as_ref()
                        .or(game.logo_url.as_ref())
                        .and_then(|url| AppState::api(cx).map(|api| api.resolve(url)));
                    chips.push(FilterChip::game(
                        game.id.clone(),
                        game.name.clone(),
                        icon_url.as_deref(),
                        cx,
                    ));
                }
                let page = cx.entity().downgrade();
                filter_chip_rail(
                    "tag-games",
                    &self.chip_scroll,
                    chips,
                    self.game.as_deref(),
                    move |game, _, cx| {
                        page.update(cx, |this, cx| this.set_game(game, cx)).ok();
                    },
                    cx,
                )
            });
        let page = cx.entity().downgrade();
        let menu = sort_menu(
            "tag-sort",
            self.sort,
            &tag_sort_options(),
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
                .children(rail)
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_none()
                        .items_center()
                        .child(menu),
                ),
            cx,
        )
    }

    /// `TagClipsSection`.
    fn render_clips(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let list = &self.clips;
        if list.rows.is_empty() {
            return if list.loading || self.tag.is_empty() {
                loading_state(cx).into_any_element()
            } else if list.error.is_some() {
                load_error(
                    t("Couldn't load clips"),
                    cx.listener(|this, _, _, cx| this.retry(cx)),
                    cx,
                )
                .into_any_element()
            } else {
                empty_state_with(
                    "tag",
                    tf("No clips tagged #{tag}", &[("tag", &self.tag)]),
                    Some(if self.game.is_some() {
                        t("Try a different game or clear the filter.")
                    } else {
                        t("Try a different hashtag.")
                    }),
                    None,
                    EmptySize::Lg,
                    cx,
                )
                .into_any_element()
            };
        }
        div()
            .child(clip_grid(&list.rows, opener(list.rows.clone()), window, cx))
            .children(self.render_sentinel(cx))
            .into_any_element()
    }

    /// The spot under the clips: a spinner while the next page loads, or
    /// the failure with a retry.
    fn render_sentinel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let list = &self.clips;
        let failed = list.error.is_some();
        if !(list.has_more || list.loading_more || failed) {
            return None;
        }
        let p = cx.palette().clone();
        let content = if list.loading_more {
            Some(spinner(12., p.foreground_faint).into_any_element())
        } else if failed {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .fs_xs()
                    .text_color(p.foreground_muted)
                    .child(icon_sized("circle-alert", 16., p.danger))
                    .child(t("Couldn't load more clips"))
                    .child(
                        Button::new("tag-retry")
                            .ghost()
                            .small()
                            .label(t("Retry"))
                            .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        Some(
            div()
                .mt(px(24.))
                .flex()
                .min_h(px(24.))
                .items_center()
                .justify_center()
                .children(content),
        )
    }
}

/// The tag sorts (`SORTS`), with `SortDropdown`'s default icons.
fn tag_sort_options() -> Vec<SortOption<FeedSort>> {
    vec![
        SortOption {
            key: FeedSort::Top,
            label: t("Top"),
            icon: "trophy",
        },
        SortOption {
            key: FeedSort::Recent,
            label: t("Recent"),
            icon: "clock-3",
        },
    ]
}

impl Render for TagPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.clips.rows.is_empty()
            && near_end(&self.scroll)
            && let Some(request) = self.clips.next()
        {
            self.fetch_clips(request, cx);
        }
        let pin = pinned(&self.scroll, TOOLBAR_INDEX);
        let toolbar = self.render_toolbar(cx);
        let (in_flow, overlay) = if pin {
            (div().flex_none().h(px(48.)), Some(toolbar))
        } else {
            (toolbar, None)
        };
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("tag-scroll")
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .smooth_scroll(&self.scroll)
                    .py(px(CONTENT_PADDING))
                    .child(div().px(px(CONTENT_PADDING)).child(self.render_header(cx)))
                    .child(in_flow)
                    .child(
                        div()
                            .px(px(CONTENT_PADDING))
                            .child(self.render_clips(window, cx)),
                    ),
            )
            .when_some(overlay, |this, toolbar| {
                this.child(div().absolute().top_0().left_0().right_0().child(toolbar))
            })
    }
}
