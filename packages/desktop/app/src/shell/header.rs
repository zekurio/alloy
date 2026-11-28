//! The app header (`HomeHeader`): brand and history buttons, the search
//! field with its results popover, the account menu, and window controls.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{Escape, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Shell;
use crate::app::AppState;
use crate::i18n::t;
use crate::router::Route;
use crate::search::{Dismiss, SearchPopover};
use crate::theme::ActivePalette;
use crate::ui::menu::{Menu, MenuEntry, Popup};
use crate::ui::{
    CONTENT_PADDING, HEADER_HEIGHT, RADIUS_LG, RADIUS_MD, TextScale, avatar, icon, icon_sized, kbd,
};
use crate::{pages, settings};

/// The Alloy mark in the accent color, with the mono wordmark beside it.
pub fn logo(size: f32, show_text: bool, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(if size >= 36. { 10. } else { 8. }))
        .child(
            svg()
                .path("logo-mark.svg")
                .size(px(size))
                .flex_none()
                .text_color(p.accent),
        )
        .when(show_text, |this| {
            this.child(
                div()
                    .mono()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px((size * 0.56).round()))
                    .line_height(px(size))
                    .text_color(p.foreground)
                    .child("alloy"),
            )
        })
}

/// Lets a frameless window move when dragged here.
fn draggable<E: InteractiveElement + 'static>(element: E) -> E {
    element
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count >= 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
}

/// A full-width strip that moves the window, with its controls on the right,
/// for screens without the app header.
pub fn drag_region(cx: &App) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(40.))
        .flex()
        .child(draggable(div().id("drag").flex_1().h_full()))
        .child(window_controls(cx))
}

fn window_control(
    id: &'static str,
    icon_name: &'static str,
    danger: bool,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette();
    let (hover_bg, hover_fg) = if danger {
        (p.danger, white())
    } else {
        (p.surface_raised, p.foreground)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h_full()
        .w(px(48.))
        .text_color(p.foreground_muted)
        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(icon_name).size(px(16.)))
}

pub fn window_controls(cx: &App) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .h_full()
        .items_stretch()
        .child(
            window_control("minimize", "minus", false, cx)
                .window_control_area(WindowControlArea::Min)
                .on_click(|_, window, _| window.minimize_window()),
        )
        .child(
            window_control("maximize", "maximize-2", false, cx)
                .window_control_area(WindowControlArea::Max)
                .on_click(|_, window, _| window.zoom_window()),
        )
        .child(
            window_control("close", "x", true, cx)
                .window_control_area(WindowControlArea::Close)
                .on_click(|_, window, cx| crate::close_window(window, cx)),
        )
}

pub struct Header {
    shell: WeakEntity<Shell>,
    search: Entity<InputState>,
    results: Entity<SearchPopover>,
    search_open: bool,
    /// Where the search field was last drawn, so a click on it doesn't count
    /// as a click outside the results.
    search_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    account_open: Popup,
    _subscriptions: Vec<Subscription>,
}

impl Header {
    pub fn new(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search...")));
        let results = cx.new(SearchPopover::new);
        let subscription =
            cx.subscribe_in(
                &search,
                window,
                |this, state, event, window, cx| match event {
                    InputEvent::Change => {
                        let query = state.read(cx).value().to_string();
                        this.search_open = !query.trim().is_empty();
                        cx.set_global(crate::search::SearchQuery(query.clone()));
                        this.results
                            .update(cx, |results, cx| results.set_query(query, cx));
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        this.search_open = !state.read(cx).value().trim().is_empty();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if this.search_open => {
                        this.results
                            .update(cx, |results, cx| results.commit_active(window, cx));
                    }
                    _ => {}
                },
            );
        let close = cx.subscribe_in(&results, window, |this, _, _: &Dismiss, window, cx| {
            this.clear_search(window, cx)
        });
        Self {
            shell,
            search,
            results,
            search_open: false,
            search_bounds: Rc::default(),
            account_open: Popup::default(),
            _subscriptions: vec![subscription, close],
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.search_open = false;
        cx.set_global(crate::search::SearchQuery::default());
        cx.notify();
    }

    fn render_brand(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (can_back, can_forward) = self
            .shell
            .upgrade()
            .map(|shell| {
                let shell = shell.read(cx);
                (shell.can_go_back(), shell.can_go_forward())
            })
            .unwrap_or_default();
        let nav_button =
            |id: &'static str, icon_name: &'static str, enabled: bool, label: SharedString| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(36.))
                    .rounded(px(RADIUS_MD))
                    .map(|this| {
                        if enabled {
                            let hover = p.foreground;
                            this.text_color(p.foreground_muted)
                                .cursor_pointer()
                                .hover(move |style| style.text_color(hover))
                        } else {
                            this.text_color(p.foreground_faint).opacity(0.45)
                        }
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .child(icon(icon_name).size(px(20.)))
            };
        div()
            .flex()
            .flex_none()
            .items_center()
            .pl(px(10.))
            .child(
                div()
                    .id("home-link")
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, cx| super::navigate(Route::Home, window, cx))
                    .child(logo(32., true, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .child(
                        nav_button("back", "chevron-left", can_back, t("Go back")).when(
                            can_back,
                            |this| {
                                this.on_click(cx.listener(|this, _, window, cx| {
                                    this.shell
                                        .update(cx, |shell, cx| shell.back(window, cx))
                                        .ok();
                                }))
                            },
                        ),
                    )
                    .child(
                        nav_button("forward", "chevron-right", can_forward, t("Go forward")).when(
                            can_forward,
                            |this| {
                                this.on_click(cx.listener(|this, _, window, cx| {
                                    this.shell
                                        .update(cx, |shell, cx| shell.forward(window, cx))
                                        .ok();
                                }))
                            },
                        ),
                    ),
            )
    }

    fn render_search(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let has_value = !self.search.read(cx).value().is_empty();
        let has_query = !self.search.read(cx).value().trim().is_empty();
        let input = gpui_kit::component::input::Input::new(&self.search).appearance(false);
        let search_bounds = self.search_bounds.clone();
        div()
            .relative()
            .w_full()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The arrow keys, Enter, and Escape drive the open results.
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.search_open
                    && this
                        .results
                        .update(cx, |results, cx| results.move_active(-1, cx))
                {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.search_open
                    && this
                        .results
                        .update(cx, |results, cx| results.move_active(1, cx))
                {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.search_open {
                    this.clear_search(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .w_full()
                    .pl(px(10.))
                    .pr(px(8.))
                    .gap(px(8.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .fs_sm()
                    .map(|this| {
                        if focused {
                            this.border_color(p.accent)
                                .bg(p.surface_raised)
                                .shadow(vec![BoxShadow {
                                    color: p.accent_soft,
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(0.),
                                    spread_radius: px(3.),
                                    inset: false,
                                }])
                        } else {
                            this.border_color(p.border)
                        }
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| search_bounds.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(icon_sized(
                        "search",
                        14.,
                        if focused {
                            p.accent
                        } else {
                            p.foreground_faint
                        },
                    ))
                    .child(div().flex_1().min_w_0().child(input))
                    .map(|this| {
                        if has_value {
                            let hover = p.accent;
                            this.child(
                                div()
                                    .id("clear-search")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.))
                                    .rounded(px(4.))
                                    .text_color(p.foreground_faint)
                                    .cursor_pointer()
                                    .hover(move |style| style.text_color(hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_search(window, cx)
                                    }))
                                    .child(icon("x").size(px(12.))),
                            )
                        } else {
                            this.child(kbd(t("Ctrl K"), cx))
                        }
                    }),
            )
            .when(self.search_open && has_query, |this| {
                let search_bounds = self.search_bounds.clone();
                let dismiss = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let on_field = search_bounds
                        .get()
                        .is_some_and(|bounds| bounds.contains(&event.position));
                    if !on_field {
                        this.search_open = false;
                        cx.notify();
                    }
                });
                // As wide as the field, 8 px below it.
                this.child(
                    div()
                        .absolute()
                        .top_full()
                        .left_0()
                        .right_0()
                        .pt(px(8.))
                        .child(
                            deferred(
                                div()
                                    .id("search-results")
                                    .w_full()
                                    .on_mouse_down_out(dismiss)
                                    .child(self.results.clone()),
                            )
                            .with_priority(1),
                        ),
                )
            })
    }

    fn render_account(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let Some(user) = AppState::user(cx) else {
            return div().into_any_element();
        };
        let name: SharedString = user.display_label().to_owned().into();
        let handle = user.username.clone();
        let image = user.image.as_deref().map(|image| {
            AppState::api(cx)
                .map(|api| api.resolve(image))
                .unwrap_or_default()
        });
        let open = self.account_open.is_open();
        let chevron_hover = p.foreground_dim;
        let trigger = div()
            .id("account-trigger")
            .group("account-trigger")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(36.))
            .max_w(px(192.))
            .py(px(2.))
            .pl(px(2.))
            .pr_2()
            .rounded_full()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.account_open.toggle();
                // The menu's storage line refetches each time it opens.
                if this.account_open.is_open() {
                    crate::pages::invalidate_storage(cx);
                }
                cx.notify();
            }))
            .child(avatar(&user.id, image.as_deref(), 32., cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .fs_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name.clone()),
            )
            // `hover:brightness-110`, which GPUI can't filter: the chevron
            // lifts a step instead.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .text_color(p.foreground_faint)
                    .group_hover("account-trigger", move |style| {
                        style.text_color(chevron_hover)
                    })
                    .child(icon("chevron-down").size(px(16.))),
            );
        let secondary = (handle != name.as_ref()).then(|| format!("@{handle}"));
        let profile_handle = handle.clone();
        let shell = self.shell.clone();
        let header = cx.entity().downgrade();
        div()
            .relative()
            .child(trigger)
            .when(open, |this| {
                this.child(
                    Menu::new("account-menu", move |_, cx| {
                        header
                            .update(cx, |this, cx| {
                                this.account_open.dismiss();
                                cx.notify();
                            })
                            .ok();
                    })
                    .min_width(220.)
                    .offset(CONTENT_PADDING + (HEADER_HEIGHT - 36.) / 2. + 1.)
                    .entry(MenuEntry::Custom(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .px_3()
                            .py_2()
                            .child(
                                div()
                                    .truncate()
                                    .fs_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.foreground)
                                    .child(name.clone()),
                            )
                            .when_some(secondary, |this, secondary| {
                                this.child(
                                    div()
                                        .truncate()
                                        .fs_xs()
                                        .text_color(p.foreground_faint)
                                        .child(secondary),
                                )
                            })
                            .into_any_element(),
                    ))
                    .entry(MenuEntry::Separator)
                    .entry(
                        MenuEntry::item("profile", t("Profile"), move |window, cx| {
                            super::navigate(
                                Route::Profile {
                                    username: profile_handle.clone(),
                                    tab: Default::default(),
                                },
                                window,
                                cx,
                            )
                        })
                        .icon("user"),
                    )
                    .entry(
                        MenuEntry::item("settings", t("Settings"), |window, cx| {
                            settings::open(None, window, cx)
                        })
                        .icon("settings"),
                    )
                    .entry(MenuEntry::Separator)
                    .entry(MenuEntry::Custom(
                        div()
                            .px_3()
                            .py_2()
                            .child(pages::storage_quota_compact(cx))
                            .into_any_element(),
                    ))
                    .entry(MenuEntry::Separator)
                    .entry(
                        MenuEntry::item("sign-out", t("Sign out"), move |window, cx| {
                            shell
                                .update(cx, |shell, cx| shell.try_sign_out(window, cx))
                                .ok();
                        })
                        .icon("log-out")
                        .destructive(),
                    ),
                )
            })
            .into_any_element()
    }
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        draggable(
            div()
                .id("app-header")
                .flex()
                .items_center()
                .gap_3()
                .size_full()
                .border_b_1()
                .border_color(p.border)
                .bg(p.surface),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .child(self.render_brand(cx)),
        )
        .child(
            div()
                .flex_shrink(1.)
                .w(px(512.))
                .min_w(px(192.))
                .child(self.render_search(window, cx)),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .justify_end()
                .gap(px(6.))
                .child(self.render_account(cx))
                .child(div().ml_1().h_full().child(window_controls(cx))),
        )
    }
}
