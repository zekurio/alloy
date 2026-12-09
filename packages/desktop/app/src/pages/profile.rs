//! A user's profile (`UserProfileLayout`): the banner and identity, the tab
//! nav, and the tab's content. The Clips tab (`/u/$username/all`, which the
//! bare `/u/$username` redirects to) and the Screenshots tab list uploads
//! with a game filter and sort (`ProfileClipsSection`); the Games tab lists
//! the games they posted in (`ProfileGamesSection`).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::browse::{ProfileSort, UserMediaQuery, is_not_found};
use crate::api::{Clip, Game, MediaFilter, ProfileCounts, UserProfile, UserProfileViewer};
use crate::app::AppState;
use crate::components::browse::{FilterChip, filter_chip_rail, pinned, route_not_found};
use crate::components::clip_card::{clip_grid, load_error, loading_state};
use crate::components::game_card::{game_card, games_grid};
use crate::components::media::{banner_gradient, profile_banner_height, skeleton};
use crate::components::paged::{Page, Paged, Request, spawn_page};
use crate::components::toolbar::{SortOption, sort_menu, toolbar};
use crate::format;
use crate::i18n::{t, tf, tp};
use crate::pages::ClipsRevision;
use crate::pages::feed::opener;
use crate::router::{ProfileTab, Route};
use crate::runtime;
use crate::settings::panel::error_message;
use crate::shell::{navigate, replace_route};
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::menu::Popup;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::toast;
use crate::ui::{
    Button, CONTENT_PADDING, EmptySize, RAIL_WIDTH, TextScale, avatar_colors, content_empty_state,
    empty_state_with, icon_sized,
};

/// The server's page sizes: one page of every upload feeds the game filter,
/// and the listing pages in thirties.
const BASE_PAGE_LIMIT: u32 = 50;
const MEDIA_PAGE_LIMIT: u32 = 30;
const GAMES_PAGE_LIMIT: u32 = 24;

/// The scroll region's children: identity, tabs, toolbar, content.
const TOOLBAR_INDEX: usize = 2;

enum ProfileState {
    Loading,
    Ready(UserProfile),
    NotFound,
    Failed,
}

pub struct ProfilePage {
    username: String,
    /// `Clips` (the index) shows as `All`, the web's Clips tab.
    tab: ProfileTab,
    profile: ProfileState,
    viewer: Option<UserProfileViewer>,
    /// The viewer chose to see a profile they blocked (`BlockedGate`).
    revealed: bool,
    unblocking: bool,
    /// The last unblock failed: the button offers to try again
    /// (`FeedbackButton`'s error state); the message went to a toast.
    unblock_failed: bool,
    sort: ProfileSort,
    /// The game slug the uploads are narrowed to.
    game: Option<String>,
    /// The tab's uploads across every game, which keep the game filter's
    /// options while one game is selected.
    base: Option<Vec<Clip>>,
    base_generation: u64,
    clips: Paged<Clip>,
    games: Paged<Game>,
    sort_open: Popup,
    scroll: ScrollHandle,
    chip_scroll: ScrollHandle,
}

impl ProfilePage {
    pub fn new(
        username: String,
        tab: ProfileTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tab = match tab {
            ProfileTab::Clips => {
                let route = Route::Profile {
                    username: username.clone(),
                    tab: ProfileTab::All,
                };
                cx.defer(move |cx| replace_route(route, cx));
                ProfileTab::All
            }
            tab => tab,
        };
        let mut page = Self {
            username,
            tab,
            profile: ProfileState::Loading,
            viewer: None,
            revealed: false,
            unblocking: false,
            unblock_failed: false,
            sort: ProfileSort::Recent,
            game: None,
            base: None,
            base_generation: 0,
            clips: Paged::default(),
            games: Paged::default(),
            sort_open: Popup::default(),
            scroll: ScrollHandle::new(),
            chip_scroll: ScrollHandle::new(),
        };
        cx.observe_global::<ClipsRevision>(|this, cx| this.refresh(cx))
            .detach();
        page.load_profile(window, cx);
        page.load_tab(cx);
        page
    }

    /// Clips changed elsewhere (`invalidateClipCaches`): refetches the
    /// uploads' first page behind what is on screen. The games list and the
    /// counts aren't clip caches on the web either.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.tab != ProfileTab::Games {
            self.load_base(cx);
            let request = self.clips.refresh();
            self.fetch_clips(request, cx);
        }
    }

    fn load_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let username = self.username.clone();
        let task = runtime::io(async move {
            let (profile, viewer) = futures::join!(api.user(&username), api.user_viewer(&username));
            Ok((profile, viewer))
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok((profile, viewer)) = task.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.profile = match profile {
                    Ok(profile) => ProfileState::Ready(profile),
                    Err(error) if is_not_found(&error) => ProfileState::NotFound,
                    Err(error) => {
                        log::warn!("Couldn't load profile {}: {error:#}", this.username);
                        ProfileState::Failed
                    }
                };
                this.viewer = viewer.ok();
                if this.gated() {
                    let page = cx.entity().downgrade();
                    let gate = cx.new(|_| BlockedGate {
                        handle: this.username.clone(),
                        page,
                    });
                    dialog::open(gate, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether a profile the viewer blocked waits behind the gate.
    fn gated(&self) -> bool {
        self.viewer
            .as_ref()
            .and_then(|viewer| viewer.viewer)
            .is_some_and(|viewer| viewer.is_blocked && !viewer.is_self)
            && !self.revealed
    }

    fn media(&self) -> MediaFilter {
        match self.tab {
            ProfileTab::Screenshots => MediaFilter::Image,
            _ => MediaFilter::Video,
        }
    }

    /// Loads what the current tab shows from the start.
    fn load_tab(&mut self, cx: &mut Context<Self>) {
        if self.tab == ProfileTab::Games {
            let request = self.games.restart(false);
            self.fetch_games(request, cx);
        } else {
            self.base = None;
            self.load_base(cx);
            let request = self.clips.restart(false);
            self.fetch_clips(request, cx);
        }
        cx.notify();
    }

    fn load_base(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.base_generation += 1;
        let generation = self.base_generation;
        let username = self.username.clone();
        // The Clips tab draws its game options from every upload; the
        // Screenshots tab from its screenshots in the selected order.
        let query = match self.tab {
            ProfileTab::Screenshots => UserMediaQuery {
                media: MediaFilter::Image,
                sort: self.sort,
                limit: MEDIA_PAGE_LIMIT,
                ..Default::default()
            },
            _ => UserMediaQuery {
                media: MediaFilter::All,
                limit: BASE_PAGE_LIMIT,
                ..Default::default()
            },
        };
        let task = runtime::io(async move { api.user_media(&username, &query).await });
        cx.spawn(async move |this, cx| {
            let Ok(rows) = task.await else { return };
            this.update(cx, |this, cx| {
                if this.base_generation == generation {
                    this.base = Some(rows);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn fetch_clips(&mut self, request: Request, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let username = self.username.clone();
        let offset = request.offset();
        let query = UserMediaQuery {
            media: self.media(),
            sort: self.sort,
            game: self.game.clone(),
            limit: MEDIA_PAGE_LIMIT,
            offset,
        };
        spawn_page(
            request,
            async move {
                let rows = api.user_media(&username, &query).await?;
                Ok(Page::offset(rows, offset, MEDIA_PAGE_LIMIT))
            },
            |this: &mut Self| &mut this.clips,
            cx,
        );
    }

    fn fetch_games(&mut self, request: Request, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let username = self.username.clone();
        let offset = request.offset();
        spawn_page(
            request,
            async move {
                let rows = api.user_games(&username, GAMES_PAGE_LIMIT, offset).await?;
                Ok(Page::offset(rows, offset, GAMES_PAGE_LIMIT))
            },
            |this: &mut Self| &mut this.games,
            cx,
        );
    }

    /// Opens a tab, with the filters the web's tab links reset to.
    fn set_tab(&mut self, tab: ProfileTab, game: Option<String>, cx: &mut Context<Self>) {
        if self.tab == tab && self.game == game {
            return;
        }
        self.tab = tab;
        self.game = game;
        self.sort = ProfileSort::Recent;
        self.sort_open.dismiss();
        replace_route(
            Route::Profile {
                username: self.username.clone(),
                tab,
            },
            cx,
        );
        self.load_tab(cx);
    }

    fn set_sort(&mut self, sort: ProfileSort, cx: &mut Context<Self>) {
        self.sort_open.dismiss();
        if self.sort != sort {
            self.sort = sort;
            if self.tab == ProfileTab::Screenshots {
                self.load_base(cx);
            }
            let request = self.clips.restart(false);
            self.fetch_clips(request, cx);
        }
        cx.notify();
    }

    fn set_game(&mut self, game: Option<String>, cx: &mut Context<Self>) {
        if self.game != game {
            self.game = game;
            let request = self.clips.restart(false);
            self.fetch_clips(request, cx);
            cx.notify();
        }
    }

    /// The "Load more" button, which also retries a page that failed.
    fn load_more_clips(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.clips.retry() {
            self.fetch_clips(request, cx);
            cx.notify();
        }
    }

    fn load_more_games(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.games.retry() {
            self.fetch_games(request, cx);
            cx.notify();
        }
    }

    fn unblock(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.unblocking {
            return;
        }
        // Optimistic: the button hides at once and comes back on failure.
        self.set_blocked(false);
        self.unblocking = true;
        self.unblock_failed = false;
        let username = self.username.clone();
        let task = runtime::io(async move { api.unblock_user(&username).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.unblocking = false;
                if let Err(error) = result {
                    this.set_blocked(true);
                    this.unblock_failed = true;
                    toast::error(error_message(&error, "Something went wrong"), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn set_blocked(&mut self, blocked: bool) {
        if let Some(viewer) = self
            .viewer
            .as_mut()
            .and_then(|viewer| viewer.viewer.as_mut())
        {
            viewer.is_blocked = blocked;
        }
    }

    fn counts(&self) -> Option<ProfileCounts> {
        let ProfileState::Ready(profile) = &self.profile else {
            return None;
        };
        Some(
            self.viewer
                .as_ref()
                .and_then(|viewer| viewer.counts)
                .unwrap_or(profile.counts),
        )
    }

    /// `ProfileIdentity`: the banner, then the avatar overlapping it beside
    /// the handle and post count.
    fn render_identity(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let profile = match &self.profile {
            ProfileState::Ready(profile) => profile,
            ProfileState::Failed => {
                return empty_state_with(
                    "user-x",
                    t("Couldn't load profile"),
                    None,
                    None,
                    EmptySize::Lg,
                    cx,
                )
                .into_any_element();
            }
            _ => return self.render_identity_skeleton(width, cx).into_any_element(),
        };
        let user = &profile.user;
        let api = AppState::api(cx);
        let resolve = |path: &Option<String>| {
            path.as_deref()
                .and_then(|path| api.as_ref().map(|api| api.resolve(path)))
        };
        let banner_url = resolve(&user.banner);
        let banner = banner_url
            .as_deref()
            .and_then(|url| crate::images::remote(url, cx));
        let banner_backdrop = banner_url
            .as_deref()
            .filter(|_| banner.is_some())
            .and_then(|url| crate::images::remote_blurred(url, cx));
        let banner_h = profile_banner_height(width);
        let banner_w = (banner_h * 4.).min(width);
        let image = resolve(&user.image);
        let counts = self.counts().unwrap_or_default();
        let posts = counts.clips + counts.screenshots;
        let viewer = self.viewer.as_ref().and_then(|viewer| viewer.viewer);
        let show_unblock = viewer
            .is_some_and(|viewer| viewer.is_blocked && !viewer.is_self && !viewer.is_blocked_by)
            || self.unblocking;
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(banner_h))
                    .overflow_hidden()
                    .child(banner_gradient(&user.id))
                    .when_some(banner, |this, banner| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(p.background)
                                .when_some(banner_backdrop, |this, backdrop| {
                                    this.child(div().absolute().inset_0().opacity(0.5).child(
                                        img(backdrop).size_full().object_fit(ObjectFit::Cover),
                                    ))
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .relative()
                                                .w(px(banner_w))
                                                .h(px(banner_h))
                                                .shadow(vec![BoxShadow {
                                                    color: black().opacity(0.45),
                                                    offset: point(px(0.), px(0.)),
                                                    blur_radius: px(48.),
                                                    spread_radius: px(0.),
                                                    inset: false,
                                                }])
                                                .child(
                                                    img(banner)
                                                        .size_full()
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                                // `brightness-90` over the image.
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .inset_0()
                                                        .bg(black().opacity(0.1)),
                                                ),
                                        ),
                                ),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px((banner_h * 0.25).min(64.)))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(p.background.opacity(0.7), 0.),
                                linear_color_stop(p.background.opacity(0.), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px((banner_h / 3.).min(96.)))
                            .bg(linear_gradient(
                                0.,
                                linear_color_stop(p.background, 0.),
                                linear_color_stop(p.background.opacity(0.), 1.),
                            )),
                    ),
            )
            .child(
                div().px(px(24.)).pb(px(16.)).child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(16.))
                        .child(ringed_avatar(&user.id, image.as_deref(), p.background, cx))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .fs_2xl()
                                                .semibold()
                                                .text_color(p.foreground)
                                                .child(user.username.clone()),
                                        )
                                        .child(stat_inline(
                                            posts,
                                            tp(posts, "post", "posts", &[]),
                                            cx,
                                        )),
                                )
                                .when(show_unblock, |this| {
                                    this.child(
                                        Button::new("unblock")
                                            .ghost()
                                            .small()
                                            .icon("shield-off")
                                            .label(if self.unblocking {
                                                t("Unblocking…")
                                            } else if self.unblock_failed {
                                                t("Try again")
                                            } else {
                                                t("Unblock")
                                            })
                                            .disabled(self.unblocking)
                                            .tooltip(t("Unblock"))
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.unblock(cx)),
                                            ),
                                    )
                                }),
                        ),
                ),
            )
            .into_any_element()
    }

    /// `ProfileIdentitySkeleton`.
    fn render_identity_skeleton(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .w_full()
                    .h(px(profile_banner_height(width)))
                    .bg(p.surface_raised),
            )
            .child(
                div().px(px(24.)).pb(px(16.)).child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex_none()
                                .mt(px(-52.))
                                .mx(px(-4.))
                                .p(px(4.))
                                .rounded_full()
                                .bg(p.background)
                                .child(skeleton("skeleton-avatar", px(96.), 96., 48., cx)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(6.))
                                .pt(px(10.))
                                .child(
                                    div()
                                        .flex()
                                        .items_end()
                                        .gap(px(8.))
                                        .child(skeleton("skeleton-name", px(160.), 28., 6., cx))
                                        .child(skeleton("skeleton-handle", px(80.), 16., 6., cx)),
                                )
                                .child(skeleton("skeleton-stats", px(176.), 16., 6., cx)),
                        ),
                ),
            )
    }

    /// `ProfileTabsNav`: underlined tabs with their counts.
    fn render_tabs(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let counts = self.counts();
        let tabs = [
            (ProfileTab::All, t("Clips"), counts.map(|c| c.clips)),
            (
                ProfileTab::Screenshots,
                t("Screenshots"),
                counts.map(|c| c.screenshots),
            ),
            (ProfileTab::Games, t("Games"), counts.map(|c| c.games)),
        ];
        div()
            .flex()
            .w_full()
            .gap(px(32.))
            .border_b_1()
            .border_color(p.border)
            .children(tabs.into_iter().map(|(tab, label, count)| {
                let active = self.tab == tab;
                let hover = p.foreground;
                div()
                    .id(SharedString::from(format!("profile-tab-{tab:?}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .h(px(40.))
                    .mb(px(-1.))
                    .px(px(2.))
                    .border_b_2()
                    .fs_sm()
                    .bold()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .map(|this| {
                        if active {
                            this.border_color(p.accent).text_color(p.foreground)
                        } else {
                            this.border_color(transparent_black())
                                .text_color(p.foreground_muted)
                                .hover(move |style| style.text_color(hover))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, None, cx)))
                    .child(label)
                    .when_some(count.filter(|count| *count > 0), |this, count| {
                        this.child(
                            div()
                                .fs_xs()
                                .semibold()
                                .text_color(p.foreground_muted)
                                .child(format::count(count)),
                        )
                    })
            }))
    }

    /// The games the uploads cover, by name, for the game filter.
    fn game_options(&self) -> Vec<(String, String, Option<String>)> {
        let mut games: Vec<(String, String, Option<String>)> = Vec::new();
        let rows = self.base.iter().flatten().chain(&self.clips.rows);
        for game in rows.filter_map(|clip| clip.game_ref.as_ref()) {
            if games.iter().any(|(slug, _, _)| *slug == game.slug) {
                continue;
            }
            games.push((
                game.slug.clone(),
                game.name.clone(),
                game.icon_url.clone().or(game.logo_url.clone()),
            ));
        }
        games.sort_by_key(|(_, name, _)| name.to_lowercase());
        games
    }

    /// `ClipsFilterBar`: the game filter rail and the sort menu.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let options = self.game_options();
        let rail = (!options.is_empty()).then(|| {
            let mut chips = vec![FilterChip::all("globe", t("All games"))];
            for (slug, name, icon_url) in options {
                let icon_url =
                    icon_url.and_then(|url| AppState::api(cx).map(|api| api.resolve(&url)));
                chips.push(FilterChip::game(slug, name, icon_url.as_deref(), cx));
            }
            let page = cx.entity().downgrade();
            filter_chip_rail(
                "profile-games",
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
            "profile-sort",
            self.sort,
            &profile_sort_options(),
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

    /// `ProfileClipsSection`'s list (`ClipSectionContent`) and its
    /// "Load more" button.
    fn render_clips(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let list = &self.clips;
        let screenshots = self.tab == ProfileTab::Screenshots;
        let body: AnyElement = if list.rows.is_empty() && list.error.is_some() {
            crate::ui::empty_state(
                "circle-alert",
                if screenshots {
                    t("Couldn't load screenshots")
                } else {
                    t("Couldn't load clips")
                },
                None,
                cx,
            )
            .into_any_element()
        } else if list.loading && list.rows.is_empty() {
            loading_state(cx).into_any_element()
        } else if list.rows.is_empty() {
            let seed = format!(
                "{}-{}",
                if screenshots {
                    "profile-screenshots-empty"
                } else {
                    "profile-all-empty"
                },
                self.game.as_deref().unwrap_or("none")
            );
            let (title, hint) = match &self.game {
                Some(slug) => {
                    let name = self
                        .game_options()
                        .into_iter()
                        .find(|(option, _, _)| option == slug)
                        .map(|(_, name, _)| SharedString::from(name))
                        .unwrap_or_else(|| t("this game"));
                    (
                        tf("No clips for {game} yet", &[("game", &name)]),
                        t("Try a different game or clear the filter."),
                    )
                }
                None if screenshots => (t("No screenshots yet"), t("Be the first to post one.")),
                None => (
                    t("No clips uploaded yet"),
                    t("Clips from this user will show up here once they upload."),
                ),
            };
            content_empty_state(&seed, title, Some(hint), EmptySize::Lg, cx).into_any_element()
        } else {
            clip_grid(&list.rows, opener(list.rows.clone()), window, cx)
        };
        div()
            .flex()
            .flex_col()
            .items_start()
            .child(div().w_full().child(body))
            .when(list.has_more && !list.rows.is_empty(), |this| {
                this.child(
                    div().mt(px(24.)).child(
                        Button::new("profile-more-clips")
                            .secondary()
                            .label(if list.loading_more {
                                t("Loading…")
                            } else {
                                t("Load more")
                            })
                            .disabled(list.loading_more)
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_clips(cx))),
                    ),
                )
            })
    }

    /// `ProfileGamesSection`: the games as cards that open the Clips tab
    /// narrowed to that game.
    fn render_games(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let list = &self.games;
        if list.rows.is_empty() {
            return if list.error.is_some() {
                load_error(
                    t("Couldn't load games"),
                    cx.listener(|this, _, _, cx| this.load_tab(cx)),
                    cx,
                )
            } else if list.loading {
                loading_state(cx)
            } else {
                content_empty_state(
                    &format!("profile-games-{}", self.username),
                    t("No games yet"),
                    None,
                    EmptySize::Md,
                    cx,
                )
            };
        }
        let page = cx.entity().downgrade();
        let cards = list
            .rows
            .iter()
            .map(|game| {
                let page = page.clone();
                let slug = game.slug.clone();
                game_card(
                    game,
                    move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.set_tab(ProfileTab::All, Some(slug.clone()), cx)
                        })
                        .ok();
                    },
                    cx,
                )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .items_start()
            .child(games_grid(cards, window))
            .when(list.has_more, |this| {
                this.child(
                    div().mt(px(24.)).child(
                        Button::new("profile-more-games")
                            .secondary()
                            .label(t("Load more"))
                            .disabled(list.loading_more)
                            .on_click(cx.listener(|this, _, _, cx| this.load_more_games(cx))),
                    ),
                )
            })
    }
}

/// The profile sorts (`ClipsFilterBar`'s `SORT_OPTIONS`).
fn profile_sort_options() -> Vec<SortOption<ProfileSort>> {
    vec![
        SortOption {
            key: ProfileSort::Recent,
            label: t("Newest"),
            icon: "clock-3",
        },
        SortOption {
            key: ProfileSort::Oldest,
            label: t("Oldest"),
            icon: "rotate-ccw-clock",
        },
        SortOption {
            key: ProfileSort::Views,
            label: t("Most viewed"),
            icon: "eye",
        },
    ]
}

/// The 96 px profile avatar with its 4 px ring in the page background,
/// overlapping the banner by half its height.
fn ringed_avatar(seed: &str, image: Option<&str>, ring: Hsla, cx: &mut App) -> Div {
    let (bg, fg) = avatar_colors(seed);
    let loaded = image.and_then(|url| crate::images::remote(url, cx));
    // The ring sits outside the avatar's box, so it adds no layout height.
    div()
        .flex_none()
        .mt(px(-52.))
        .mb(px(-4.))
        .mx(px(-4.))
        .p(px(4.))
        .rounded_full()
        .bg(ring)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(96.))
                .rounded_full()
                .overflow_hidden()
                .bg(bg)
                .map(|this| match loaded {
                    Some(image) => this.child(
                        img(image)
                            .size_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    ),
                    None => this.child(icon_sized("user", 53., fg)),
                }),
        )
}

/// `StatInline`: a count beside its uppercase label, on the 21 px line the
/// web's body line height gives it.
fn stat_inline(value: u64, label: SharedString, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .items_baseline()
        .gap(px(4.))
        .h(px(21.))
        .pt(px(2.))
        .child(
            div()
                .fs_sm()
                .semibold()
                .text_color(p.foreground)
                .child(format::count(value)),
        )
        .child(
            div()
                .fs_xs()
                .semibold()
                .text_color(p.foreground_muted)
                .child(label.to_uppercase()),
        )
}

impl Render for ProfilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.profile, ProfileState::NotFound) {
            return div()
                .size_full()
                .px(px(CONTENT_PADDING))
                .child(route_not_found(
                    t("User not found"),
                    t("This user doesn't exist."),
                    cx,
                ))
                .into_any_element();
        }
        let width = f32::from(window.viewport_size().width) - RAIL_WIDTH;
        let clips_tab = self.tab != ProfileTab::Games;
        // With no posts and no game filter to clear, the toolbar has nothing
        // to do.
        let show_toolbar =
            clips_tab && (self.game.is_some() || self.clips.loading || !self.clips.rows.is_empty());
        let pin = show_toolbar && pinned(&self.scroll, TOOLBAR_INDEX);
        let toolbar = show_toolbar.then(|| self.render_toolbar(cx));
        let (in_flow, overlay) = match toolbar {
            Some(toolbar) if pin => (Some(div().flex_none().h(px(48.))), Some(toolbar)),
            Some(toolbar) => (Some(toolbar), None),
            None => (None, None),
        };
        let content = if clips_tab {
            self.render_clips(window, cx)
        } else {
            self.render_games(window, cx)
        };
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("profile-scroll")
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .smooth_scroll(&self.scroll)
                    .pb(px(CONTENT_PADDING))
                    .child(self.render_identity(width, cx))
                    .child(
                        div()
                            .px(px(CONTENT_PADDING))
                            .pb(px(if show_toolbar { 0. } else { 24. }))
                            .child(self.render_tabs(cx)),
                    )
                    // A spacer keeps the slot's index while the toolbar is
                    // absent.
                    .child(in_flow.unwrap_or_else(div))
                    .child(div().px(px(CONTENT_PADDING)).child(content)),
            )
            .when_some(overlay, |this, toolbar| {
                this.child(div().absolute().top_0().left_0().right_0().child(toolbar))
            })
            .into_any_element()
    }
}

/// `BlockedGate`: asks before showing a profile the viewer blocked; going
/// back leaves for the home feed.
struct BlockedGate {
    handle: String,
    page: WeakEntity<ProfilePage>,
}

impl BlockedGate {
    fn reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page
            .update(cx, |page, cx| {
                page.revealed = true;
                cx.notify();
            })
            .ok();
        dialog::close(cx.entity_id(), window, cx);
    }
}

impl ModalView for BlockedGate {
    fn request_dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        window.defer(cx, |window, cx| navigate(Route::Home, window, cx));
        true
    }
}

impl Render for BlockedGate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        // The profile went away under the gate (history navigation).
        if self.page.upgrade().is_none() {
            window.defer(cx, move |window, cx| dialog::close(id, window, cx));
        }
        dialog::panel(384., cx)
            .rounded(px(12.))
            .border_color(p.border.opacity(0.8))
            .p(px(16.))
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().fs_base().medium().child(t("Show this profile?")))
                    .child(div().fs_sm().text_color(p.foreground_dim).child(tf(
                        "You've blocked @{handle}. Do you want to show their profile anyway?",
                        &[("handle", &self.handle)],
                    ))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("gate-back")
                            .outline()
                            .label(t("Go back"))
                            .on_click(move |_, window, cx| {
                                dialog::close(id, window, cx);
                                navigate(Route::Home, window, cx);
                            }),
                    )
                    .child(
                        Button::new("gate-show")
                            .label(t("Show profile"))
                            .on_click(cx.listener(|this, _, window, cx| this.reveal(window, cx))),
                    ),
            )
    }
}
