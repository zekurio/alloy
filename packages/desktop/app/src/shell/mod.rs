//! The app shell (`AppShell`): the header with navigation, search, and the
//! account menu; the icon rail; and the page area. Pages navigate through
//! [`navigate`] and friends, which reach the shell through a global handle.

mod header;
mod rail;

use std::rc::Rc;

use gpui_kit::*;

use crate::app::AlloyApp;
use crate::pages::{self, Page};
use crate::router::{History, Route};
use crate::theme::ActivePalette;
use crate::ui::{HEADER_HEIGHT, RAIL_WIDTH};

pub use header::{drag_region, logo};

actions!(alloy, [GoBack, GoForward, FocusSearch]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("alt-left", GoBack, None),
        KeyBinding::new("alt-right", GoForward, None),
        KeyBinding::new("ctrl-k", FocusSearch, None),
        KeyBinding::new("cmd-k", FocusSearch, None),
    ]);
}

struct ShellHandle(WeakEntity<Shell>);

/// Completes a navigation a [`LeaveGuard`] held back.
pub type Proceed = Box<dyn FnOnce(&mut Window, &mut App)>;
/// Asks whether to leave, running the [`Proceed`] it gets to leave after all.
pub type ConfirmLeave = dyn Fn(Proceed, &mut Window, &mut App);

/// Asks before the page is left while it holds unsaved work (the web's
/// router blocker). Cleared whenever the page changes; a page leaving on
/// purpose clears it first.
#[derive(Clone)]
pub struct LeaveGuard {
    /// Whether leaving now would lose work.
    pub blocks: Rc<dyn Fn(&App) -> bool>,
    /// Asks the user, running `proceed` to leave after all.
    pub confirm: Rc<ConfirmLeave>,
}

impl Global for ShellHandle {}

pub struct Shell {
    app: WeakEntity<AlloyApp>,
    history: History,
    page: Page,
    header: Entity<header::Header>,
    focus: FocusHandle,
    leave_guard: Option<LeaveGuard>,
}

impl Shell {
    pub fn new(app: WeakEntity<AlloyApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(ShellHandle(cx.entity().downgrade()));
        let route = Route::Home;
        let page = pages::build(&route, window, cx);
        let shell = cx.entity().downgrade();
        let header = cx.new(|cx| header::Header::new(shell, window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            app,
            history: History::new(route),
            page,
            header,
            focus,
            leave_guard: None,
        }
    }

    pub fn route(&self) -> &Route {
        self.history.current()
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    pub fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if *self.history.current() == route {
            return;
        }
        self.leave(window, cx, move |shell, window, cx| {
            shell.history.push(route);
            shell.show_current(window, cx);
        });
    }

    /// Opens `route` in place of the current entry.
    pub fn redirect(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx, move |shell, window, cx| {
            shell.history.replace(route);
            shell.show_current(window, cx);
        });
    }

    /// Runs `go` unless the page's leave guard holds it back for the user.
    fn leave(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        go: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(guard) = self.leave_guard.clone().filter(|guard| (guard.blocks)(cx)) else {
            return go(self, window, cx);
        };
        let shell = cx.entity().downgrade();
        (guard.confirm)(
            Box::new(move |window, cx| {
                shell.update(cx, |shell, cx| go(shell, window, cx)).ok();
            }),
            window,
            cx,
        );
    }

    /// Swaps the current entry without adding to the history, for filter
    /// changes that the web app keeps in the URL.
    pub fn replace(&mut self, route: Route, cx: &mut Context<Self>) {
        self.history.replace(route);
        cx.notify();
    }

    pub fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.can_go_back() {
            self.leave(window, cx, |shell, window, cx| {
                if shell.history.back() {
                    shell.show_current(window, cx);
                }
            });
        }
    }

    pub fn forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.can_go_forward() {
            self.leave(window, cx, |shell, window, cx| {
                if shell.history.forward() {
                    shell.show_current(window, cx);
                }
            });
        }
    }

    fn show_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_guard = None;
        let route = self.history.current().clone();
        self.page = pages::build(&route, window, cx);
        cx.notify();
    }

    pub fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| app.sign_out(window, cx)).ok();
        });
    }

    /// The account menu's sign-out, which stays signed in when it fails.
    pub fn try_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| app.try_sign_out(window, cx)).ok();
        });
    }
}

fn with_shell(cx: &mut App, f: impl FnOnce(&mut Shell, &mut Context<Shell>) + 'static) {
    if let Some(shell) = cx
        .try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
    {
        shell.update(cx, f);
    }
}

/// Opens `route`, adding it to the history.
pub fn navigate(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(shell) = cx
        .try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
    {
        shell.update(cx, |shell, cx| shell.navigate(route, window, cx));
    }
}

/// Opens `route` in place of the current entry, asking first if the page
/// holds unsaved work.
pub fn redirect(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(shell) = cx
        .try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
    {
        shell.update(cx, |shell, cx| shell.redirect(route, window, cx));
    }
}

/// Sets or clears the current page's [`LeaveGuard`].
pub fn set_leave_guard(guard: Option<LeaveGuard>, cx: &mut App) {
    with_shell(cx, move |shell, _| shell.leave_guard = guard);
}

/// Rewrites the current route in place.
pub fn replace_route(route: Route, cx: &mut App) {
    with_shell(cx, move |shell, cx| shell.replace(route, cx));
}

/// Signs out of the selected server and returns to the connect screen.
pub fn sign_out(window: &mut Window, cx: &mut App) {
    if let Some(shell) = cx
        .try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
    {
        shell.update(cx, |shell, cx| shell.sign_out(window, cx));
    }
}

pub fn current_route(cx: &App) -> Option<Route> {
    cx.try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
        .map(|shell| shell.read(cx).route().clone())
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let nav = self.route().nav();
        div()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.back(window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.forward(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.header
                    .update(cx, |header, cx| header.focus_search(window, cx));
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.back(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.forward(window, cx)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(p.background)
            .child(
                div()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .child(self.header.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .w(px(RAIL_WIDTH))
                            .flex_none()
                            .h_full()
                            .child(rail::rail(nav, cx)),
                    )
                    .child(
                        div()
                            .id("app-main")
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            // Cached, so a playing video or a blinking caret
                            // elsewhere doesn't redraw the whole page. Pages
                            // notify on their own changes, and global changes
                            // refresh every window, which skips the cache.
                            .child(
                                self.page
                                    .view
                                    .clone()
                                    .cached(StyleRefinement::default().size_full()),
                            )
                            .child(crate::upload::upload_center(window, cx)),
                    ),
            )
    }
}
