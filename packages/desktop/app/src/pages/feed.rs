//! The clips and screenshots feeds (`HomePageInner`): game chips and the sort
//! menu above a paged grid.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::{Clip, FeedChipGame, FeedQuery, FeedSort, MediaFilter};
use crate::app::AppState;
use crate::components::clip_card::{
    OpenClip, clip_grid, game_label_icon, load_error, loading_state,
};
use crate::components::toolbar::{chip_rail, sort_menu, sort_options, toolbar};
use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::menu::Popup;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{CONTENT_PADDING, EmptySize, content_empty_state, icon, spinner};

const PAGE_LIMIT: u32 = 20;

pub struct FeedPage {
    media: MediaFilter,
    game: Option<String>,
    sort: FeedSort,
    chips: Vec<FeedChipGame>,
    rows: Vec<Clip>,
    cursor: Option<String>,
    has_more: bool,
    loading: bool,
    loading_more: bool,
    error: Option<String>,
    sort_open: Popup,
    scroll: ScrollHandle,
    chip_scroll: ScrollHandle,
    /// Bumped per reload, so a stale page never lands in a newer list.
    generation: u64,
}

impl FeedPage {
    pub fn new(media: MediaFilter, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            media,
            game: None,
            sort: FeedSort::Recent,
            chips: Vec::new(),
            rows: Vec::new(),
            cursor: None,
            has_more: true,
            loading: true,
            loading_more: false,
            error: None,
            sort_open: Popup::default(),
            scroll: ScrollHandle::new(),
            chip_scroll: ScrollHandle::new(),
            generation: 0,
        };
        // A clip deleted from the viewer leaves the grid.
        cx.observe_global::<crate::viewer::ClipDeleted>(|this, cx| {
            let id = &cx.global::<crate::viewer::ClipDeleted>().0;
            this.rows.retain(|clip| &clip.id != id);
            cx.notify();
        })
        .detach();
        // Uploads and edits elsewhere refetch the first page behind the
        // rows on screen (`invalidateClipCaches`).
        cx.observe_global::<super::ClipsRevision>(|this, cx| this.refresh(cx))
            .detach();
        page.load_chips(cx);
        page.reload(cx);
        page
    }

    fn load_chips(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let media = self.media;
        let task = runtime::io(async move { api.feed_chips(media).await });
        cx.spawn(async move |this, cx| {
            if let Ok(chips) = task.await {
                this.update(cx, |this, cx| {
                    this.chips = chips.games;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.rows.clear();
        self.cursor = None;
        self.has_more = true;
        self.loading = true;
        self.error = None;
        self.fetch(cx);
    }

    /// Refetches from the first page, keeping the current rows until it lands.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.cursor = None;
        self.loading_more = false;
        self.fetch_page(true, cx);
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.fetch_page(false, cx);
    }

    /// Fetches the page after the cursor, replacing the rows when `replace`.
    fn fetch_page(&mut self, replace: bool, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let query = FeedQuery {
            media: self.media,
            sort: self.sort,
            game_id: self.game.clone(),
            limit: Some(PAGE_LIMIT),
            cursor: self.cursor.clone(),
            ..Default::default()
        };
        let generation = self.generation;
        let task = runtime::io(async move { api.feed(query).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                this.loading_more = false;
                match result {
                    Ok(page) => {
                        if replace {
                            this.rows = page.items;
                        } else {
                            this.rows.extend(page.items);
                        }
                        this.has_more = page.next_cursor.is_some();
                        this.cursor = page.next_cursor;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.loading_more || !self.has_more || self.error.is_some() {
            return;
        }
        self.loading_more = true;
        self.fetch(cx);
    }

    fn set_game(&mut self, game: Option<String>, cx: &mut Context<Self>) {
        if self.game != game {
            self.game = game;
            self.reload(cx);
        }
    }

    fn set_sort(&mut self, sort: FeedSort, cx: &mut Context<Self>) {
        self.sort_open.dismiss();
        if self.sort != sort {
            self.sort = sort;
            self.reload(cx);
        }
        cx.notify();
    }

    fn empty_title(&self) -> SharedString {
        match (self.media, &self.game) {
            (MediaFilter::Image, _) => t("No screenshots yet"),
            (MediaFilter::All, _) => t("No posts yet"),
            (_, None) => t("No public clips yet"),
            (_, Some(_)) => t("No clips in this game yet"),
        }
    }
}

/// Opens `clip` in the viewer, paging through `list`.
pub fn opener(list: Vec<Clip>) -> OpenClip {
    let list = Rc::new(list);
    Rc::new(move |clip: &Clip, window: &mut Window, cx: &mut App| {
        crate::viewer::open(clip.clone(), list.as_ref().clone(), window, cx)
    })
}

impl Render for FeedPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        // Infinite scroll: fetch the next page as the end comes into view.
        let max = self.scroll.max_offset().y;
        let offset = -self.scroll.offset().y;
        if self.has_more && !self.rows.is_empty() && max - offset < px(800.) {
            self.load_more(cx);
        }
        let feed_empty = !self.loading && self.rows.is_empty() && self.error.is_none();
        let show_toolbar = !feed_empty || self.game.is_some();

        let mut chips: Vec<AnyElement> = Vec::new();
        chips.push(
            crate::ui::chip("chip-all", self.game.is_none(), cx)
                .child(icon("globe").size(px(16.)))
                .child(t("All games"))
                .on_click(cx.listener(|this, _, _, cx| this.set_game(None, cx)))
                .into_any_element(),
        );
        for game in self.chips.clone() {
            let active = self.game.as_deref() == Some(game.id.as_str());
            let id = game.id.clone();
            let icon_url = game.icon_url.clone().or(game.logo_url.clone());
            chips.push(
                crate::ui::chip(SharedString::from(format!("chip-{}", game.id)), active, cx)
                    .child(game_label_icon(
                        icon_url.as_deref(),
                        16.,
                        p.foreground_faint,
                        cx,
                    ))
                    .child(game.name.clone())
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_game(Some(id.clone()), cx)),
                    )
                    .into_any_element(),
            );
        }

        let body: AnyElement = if self.loading && self.rows.is_empty() {
            loading_state(cx).into_any_element()
        } else if self.rows.is_empty() && self.error.is_some() {
            load_error(
                t("Couldn't load feed"),
                cx.listener(|this, _, _, cx| this.reload(cx)),
                cx,
            )
            .into_any_element()
        } else if self.rows.is_empty() {
            let seed = format!(
                "feed-{}:{}:{}-empty",
                self.media.as_str(),
                self.game.as_deref().unwrap_or("all"),
                self.sort.as_str()
            );
            content_empty_state(
                &seed,
                self.empty_title(),
                Some(t("Be the first to post one.")),
                EmptySize::Lg,
                cx,
            )
            .into_any_element()
        } else {
            let open = opener(self.rows.clone());
            div()
                .flex()
                .flex_col()
                .gap_6()
                .w_full()
                .child(clip_grid(&self.rows, open, window, cx))
                .when(self.loading_more, |this| {
                    this.child(
                        div()
                            .flex()
                            .justify_center()
                            .py_4()
                            .child(spinner(12., p.foreground_faint)),
                    )
                })
                .into_any_element()
        };

        let sort = self.sort;
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .when(show_toolbar, |this| {
                this.child(toolbar(
                    div()
                        .flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .child(chip_rail("feed-chips", &self.chip_scroll, chips))
                        .child(sort_menu(
                            "feed-sort",
                            sort,
                            &sort_options(),
                            self.sort_open.is_open(),
                            cx.listener(|this, _, _, cx| {
                                this.sort_open.toggle();
                                cx.notify();
                            }),
                            {
                                let page = cx.entity().downgrade();
                                move |sort, _, cx| {
                                    page.update(cx, |this, cx| this.set_sort(sort, cx)).ok();
                                }
                            },
                            {
                                let page = cx.entity().downgrade();
                                move |_, cx| {
                                    page.update(cx, |this, cx| {
                                        this.sort_open.dismiss();
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            },
                            cx,
                        )),
                    cx,
                ))
            })
            .child(
                div()
                    .id("feed-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .smooth_scroll(&self.scroll)
                    .px(px(CONTENT_PADDING))
                    .pb(px(CONTENT_PADDING))
                    .when(!show_toolbar, |this| this.pt(px(CONTENT_PADDING)))
                    .child(body),
            )
    }
}
