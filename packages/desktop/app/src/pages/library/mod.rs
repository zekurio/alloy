//! The library (`LibraryPage`, `/library`): captures on this device merged
//! with the signed-in user's uploads, filtered by game, media, and source,
//! sorted, and searched from the header.

pub mod actions;
pub mod cards;
pub mod data;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::MediaFilter;
use crate::components::clip_card::{
    auto_fill_columns, content_width, game_label_icon, loading_state,
};
use crate::components::toolbar::{SortOption, chip_rail, sort_menu, toolbar};
use crate::i18n::t;
use crate::router::Route;
use crate::search::SearchQuery;
use crate::shell::navigate;
use crate::theme::ActivePalette;
use crate::ui::menu::Popup;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{Button, CONTENT_PADDING, EmptySize, TextScale, empty_state_with, icon, spinner};
use crate::upload::{self, queue::UploadQueue};
use cards::Transfers;
use data::{GroupKind, LibraryEntry, LibrarySort, LibrarySource, LibraryStore};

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

/// `LIBRARY_SOURCE_OPTIONS`.
fn source_options() -> Vec<SortOption<LibrarySource>> {
    vec![
        SortOption {
            key: LibrarySource::All,
            label: t("All sources"),
            icon: "layers",
        },
        SortOption {
            key: LibrarySource::Server,
            label: t("Server"),
            icon: "cloud",
        },
        SortOption {
            key: LibrarySource::Local,
            label: t("Local"),
            icon: "monitor",
        },
    ]
}

/// `LIBRARY_SORT_OPTIONS`, with `SortDropdown`'s default icons.
fn sort_options() -> Vec<SortOption<LibrarySort>> {
    vec![
        SortOption {
            key: LibrarySort::Recent,
            label: t("Newest"),
            icon: "clock-3",
        },
        SortOption {
            key: LibrarySort::Oldest,
            label: t("Oldest"),
            icon: "rotate-ccw-clock",
        },
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    Media,
    Source,
    Sort,
}

pub struct LibraryPage {
    store: Entity<LibraryStore>,
    /// The active game chip; None is "All games".
    group_key: Option<String>,
    menu: Option<OpenMenu>,
    /// The toolbar menus' open state, one at a time.
    popup: Popup,
    scroll: ScrollHandle,
    chip_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl LibraryPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = LibraryStore::global(cx);
        let queue = UploadQueue::global(cx);
        Self {
            _subscriptions: vec![
                cx.observe(&store, |_, _, cx| cx.notify()),
                cx.observe(&queue, |_, _, cx| cx.notify()),
                cx.observe_global::<SearchQuery>(|_, cx| cx.notify()),
            ],
            store,
            group_key: None,
            menu: None,
            popup: Popup::default(),
            scroll: ScrollHandle::new(),
            chip_scroll: ScrollHandle::new(),
        }
    }

    fn toggle_menu(&mut self, menu: OpenMenu, cx: &mut Context<Self>) {
        if self.menu != Some(menu) {
            self.popup.dismiss();
        }
        self.menu = Some(menu);
        self.popup.toggle();
        cx.notify();
    }

    fn dismiss_menu(&mut self, cx: &mut Context<Self>) {
        self.popup.dismiss();
        cx.notify();
    }

    fn set_filters(
        &mut self,
        update: impl FnOnce(&mut data::LibraryFilters),
        cx: &mut Context<Self>,
    ) {
        self.popup.dismiss();
        self.store.update(cx, |store, cx| {
            update(&mut store.filters);
            cx.notify();
        });
    }

    fn menu_open(&self, menu: OpenMenu) -> bool {
        self.menu == Some(menu) && self.popup.is_open()
    }

    /// A toolbar dropdown wired to this page's single open menu.
    fn dropdown<K: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        menu: OpenMenu,
        value: K,
        options: &[SortOption<K>],
        apply: fn(&mut data::LibraryFilters, K),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let dismiss = cx.entity().downgrade();
        sort_menu(
            id,
            value,
            options,
            self.menu_open(menu),
            cx.listener(move |this, _, _, cx| this.toggle_menu(menu, cx)),
            move |key, _, cx| {
                page.update(cx, |this, cx| {
                    this.set_filters(|filters| apply(filters, key), cx)
                })
                .ok();
            },
            move |_, cx| {
                dismiss.update(cx, |this, cx| this.dismiss_menu(cx)).ok();
            },
            cx,
        )
        .into_any_element()
    }

    fn chips(&self, groups: &[data::GroupView], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = cx.palette().clone();
        let mut chips = vec![
            crate::ui::chip("library-chip-all", self.group_key.is_none(), cx)
                .child(icon("globe").size(px(16.)))
                .child(t("All games"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.group_key = None;
                    cx.notify();
                }))
                .into_any_element(),
        ];
        for group in groups {
            let key = group.key.clone();
            let active = self.group_key.as_deref() == Some(key.as_str());
            let chip = crate::ui::chip(
                SharedString::from(format!("library-chip-{key}")),
                active,
                cx,
            );
            let chip = match group.kind {
                GroupKind::NoGame => chip.child(icon("ban").size(px(16.))),
                GroupKind::Game => chip.child(game_label_icon(
                    group.icon_url.as_deref(),
                    16.,
                    p.foreground_faint,
                    cx,
                )),
            };
            chips.push(
                chip.child(group.label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.group_key = Some(key.clone());
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        chips
    }

    /// The grid, or the state that replaces it (`LibraryBody`).
    fn body(
        &self,
        entries: Vec<LibraryEntry>,
        loading: bool,
        has_anything: bool,
        query: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if entries.is_empty() {
            let store = self.store.read(cx);
            let state = |icon: &str, title: SharedString, hint: SharedString, cx: &App| {
                empty_state_with(icon, title, Some(hint), None, EmptySize::Lg, cx)
                    .min_h(px(352.))
                    .into_any_element()
            };
            if let Some(error) = store.error() {
                let error = SharedString::from(error.to_owned());
                return state("folder-x", t("Couldn't scan the library"), error, cx);
            }
            if loading {
                return loading_state(cx).into_any_element();
            }
            if !has_anything {
                return state(
                    "library",
                    t("Your library is empty"),
                    t("Captures and clips will appear here."),
                    cx,
                );
            }
            let hint = if query.trim().is_empty() {
                t("Pick another game or add a capture.")
            } else {
                t("Try a different search or filter.")
            };
            return state("search-x", t("No captures here"), hint, cx);
        }
        let transfers = Transfers::new(upload::queue_items(cx));
        let cards: Vec<AnyElement> = entries
            .iter()
            .map(|entry| match entry {
                LibraryEntry::Local { item } => {
                    let id = item.item.id.clone();
                    cards::capture_card(
                        item,
                        transfers.for_capture(&item.item),
                        Box::new(move |window, cx| {
                            navigate(Route::LibraryCapture { id: id.clone() }, window, cx)
                        }),
                        cx,
                    )
                }
                LibraryEntry::Cloud { row, .. } => {
                    let id = row.id.clone();
                    cards::uploaded_card(
                        row,
                        entry.local_item(),
                        transfers.for_clip(&row.id),
                        Box::new(move |window, cx| {
                            navigate(Route::LibraryClip { id: id.clone() }, window, cx)
                        }),
                        cx,
                    )
                }
            })
            .collect();
        let columns = auto_fill_columns(content_width(window), 380., 16.);
        div()
            .grid()
            .grid_cols(columns as u16)
            .gap_x(px(16.))
            .gap_y(px(24.))
            .w_full()
            .children(cards)
            .into_any_element()
    }

    /// `LibraryPagingSentinel`: a spinner while the next page loads, or the
    /// failure with a retry.
    fn sentinel(
        &self,
        paging: data::Paging,
        sort: LibrarySort,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !paging.has_next {
            return None;
        }
        let p = cx.palette().clone();
        let content = if paging.fetching {
            Some(spinner(12., p.foreground_faint).into_any_element())
        } else if paging.error {
            let store = self.store.downgrade();
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .fs_xs()
                    .text_color(p.foreground_muted)
                    .child(crate::ui::icon_sized("circle-alert", 16., p.danger))
                    .child(t("Couldn't load more clips"))
                    .child(
                        Button::new("library-paging-retry")
                            .ghost()
                            .small()
                            .label(t("Retry"))
                            .on_click(move |_, _, cx| {
                                store
                                    .update(cx, |store, cx| store.fetch_next_page(sort, true, cx))
                                    .ok();
                            }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        Some(
            div()
                .flex()
                .min_h(px(24.))
                .items_center()
                .justify_center()
                .children(content),
        )
    }
}

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = cx
            .try_global::<SearchQuery>()
            .map(|query| query.0.trim().to_owned())
            .unwrap_or_default();
        let filters = self.store.read(cx).filters;
        let sort = filters.sort;
        let (groups, entries, paging, loading, has_anything) =
            self.store.update(cx, |store, cx| {
                let uploaded = store.uploaded(sort, cx).to_vec();
                let groups = store.groups(&uploaded);
                let active = self
                    .group_key
                    .as_ref()
                    .and_then(|key| groups.iter().find(|group| &group.key == key));
                let entries = store.entries(filters, active, &query);
                let paging = store.paging(sort);
                // A filter can hide every loaded entry while older pages may
                // still match, so keep loading rather than claim it is empty.
                let loading = (store.snapshot().is_none() && store.error().is_none())
                    || store.uploads_loading(sort)
                    || (paging.has_next && !paging.error);
                let has_anything = store
                    .snapshot()
                    .is_some_and(|snapshot| snapshot.total_count > 0)
                    || !uploaded.is_empty();
                (groups, entries, paging, loading, has_anything)
            });

        // Load the next page as the end of the grid comes into view.
        let max = self.scroll.max_offset().y;
        let offset = -self.scroll.offset().y;
        if paging.has_next && !paging.fetching && !paging.error && max - offset < px(800.) {
            self.store
                .update(cx, |store, cx| store.fetch_next_page(sort, false, cx));
        }

        let chips = self.chips(&groups, cx);
        let body = self.body(entries, loading, has_anything, &query, window, cx);
        let sentinel = self.sentinel(paging, sort, cx);
        let media = self.dropdown(
            "library-media",
            OpenMenu::Media,
            filters.media,
            &media_options(),
            |filters, media| filters.media = media,
            cx,
        );
        let source = self.dropdown(
            "library-source",
            OpenMenu::Source,
            filters.source,
            &source_options(),
            |filters, source| filters.source = source,
            cx,
        );
        let sort_menu = self.dropdown(
            "library-sort",
            OpenMenu::Sort,
            filters.sort,
            &sort_options(),
            |filters, sort| filters.sort = sort,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .child(toolbar(
                div()
                    .flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .child(chip_rail("library-chips", &self.chip_scroll, chips))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .child(media)
                            .child(source)
                            .child(sort_menu),
                    ),
                cx,
            ))
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .smooth_scroll(&self.scroll)
                    .px(px(CONTENT_PADDING))
                    .pb(px(CONTENT_PADDING))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_6()
                            .w_full()
                            .child(body)
                            .when_some(sentinel, |this, sentinel| this.child(sentinel)),
                    ),
            )
    }
}
