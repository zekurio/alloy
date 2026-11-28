//! Settings › Desktop › App (`DesktopAppPanel`): saved servers
//! (`ServerSettings`, `ServerConnectForm`, `SavedServerRow`), startup and
//! updates (the desktop shell's rows), and diagnostics
//! (`DesktopLogSettings`).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use url::Url;

use crate::app::{AlloyApp, AppState};
use crate::connect::connect_flow;
use crate::i18n::{t, tf};
use crate::preferences::SavedServer;
use crate::settings::panel::{Row, divided, sections, subsection, text};
use crate::theme::ActivePalette;
use crate::ui::controls::setting_rows;
use crate::ui::dialog::{self, ConfirmDialog};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, TextScale, icon_sized};
use crate::{autostart, runtime, updater};

/// `ConnectState`.
enum Connect {
    Idle,
    Connecting(String),
}

pub struct DesktopAppPanel {
    url: Entity<InputState>,
    servers: Vec<SavedServer>,
    connect: Connect,
    _subscription: Subscription,
}

impl DesktopAppPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("alloy.example.com"));
        let subscription =
            cx.subscribe_in(&url, window, |this, url, event, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let value = url.read(cx).value().to_string();
                    this.connect_to(value, false, window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            });
        Self {
            url,
            servers: AppState::get(cx).preferences.servers(),
            connect: Connect::Idle,
            _subscription: subscription,
        }
    }

    fn connecting(&self) -> Option<&str> {
        match &self.connect {
            Connect::Connecting(url) => Some(url),
            _ => None,
        }
    }

    /// Connects to `url`, asking first when it leaves the current server.
    /// On success the app swaps to the new server's shell.
    fn connect_to(
        &mut self,
        url: String,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let url = url.trim().to_owned();
        if url.is_empty() || self.connecting().is_some() {
            return;
        }
        let current = AppState::api(cx).map(|api| api.origin_string());
        if !confirmed && current.is_some_and(|current| !same_origin(&url, &current)) {
            let view = cx.weak_entity();
            let target = url.clone();
            ConfirmDialog::open(
                t("Connect to another Alloy server?"),
                tf(
                    "Alloy will leave the current server and connect to {serverUrl}.",
                    &[("serverUrl", &url)],
                ),
                t("Switch server"),
                false,
                move |window, cx| {
                    view.update(cx, |this, cx| {
                        this.connect_to(target.clone(), true, window, cx)
                    })
                    .ok();
                    Task::ready(Ok(()))
                },
                window,
                cx,
            );
            return;
        }
        self.connect = Connect::Connecting(url.clone());
        cx.notify();
        let sessions = AppState::get(cx).sessions.clone();
        let attempt = runtime::io(async move { Ok(connect_flow(url, sessions).await) });
        cx.spawn_in(window, async move |this, cx| {
            let result = attempt.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(Ok(connection)) => {
                        this.connect = Connect::Idle;
                        this.url.update(cx, |url, cx| url.set_value("", window, cx));
                        dialog::close_all(window, cx);
                        if let Some(app) = alloy_app(window, cx) {
                            app.update(cx, |app, cx| app.show_main(connection, window, cx));
                        }
                    }
                    Ok(Err(message)) => {
                        this.connect = Connect::Idle;
                        toast::error(t(&message), cx);
                    }
                    Err(_) => {
                        this.connect = Connect::Idle;
                        toast::error(t("Couldn't connect to server."), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn forget(&mut self, server_url: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let target = server_url.clone();
        ConfirmDialog::open(
            t("Forget this Alloy server?"),
            tf(
                "Saved login data for {serverUrl} will be removed from this device.",
                &[("serverUrl", &server_url)],
            ),
            t("Forget server"),
            true,
            move |_, cx| {
                let state = AppState::get(cx);
                state.sessions.remove(&target);
                let servers = state.preferences.forget_server(&target);
                view.update(cx, |this, cx| {
                    this.servers = servers;
                    cx.notify();
                })
                .ok();
                Task::ready(Ok(()))
            },
            window,
            cx,
        );
    }

    /// `ServerSettings`.
    fn servers(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let connecting = self.connecting().map(str::to_owned);
        let busy = connecting.is_some();
        let typed = self.url.read(cx).value().trim().to_owned();
        let current = AppState::api(cx).map(|api| api.origin_string());
        let list = if self.servers.is_empty() {
            div()
                .fs_xs()
                .text_color(p.foreground_dim)
                .child(t("No saved servers yet."))
        } else {
            divided(
                self.servers.iter().enumerate().map(|(index, server)| {
                    let is_current = current
                        .as_deref()
                        .is_some_and(|current| same_origin(&server.server_url, current));
                    let this_connecting = connecting.as_deref() == Some(server.server_url.trim());
                    let switch_url = server.server_url.clone();
                    let forget_url = server.server_url.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .min_w_0()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .truncate()
                                                .fs_sm()
                                                .medium()
                                                .child(server.server_url.clone()),
                                        )
                                        .when(is_current, |this| {
                                            this.child(icon_sized("link", 14., p.foreground_dim))
                                        }),
                                )
                                .child(div().mt_1().fs_xs().text_color(p.foreground_dim).child(
                                    tf(
                                        "Server version {version}",
                                        &[("version", &server.server_version)],
                                    ),
                                )),
                        )
                        .child(
                            Button::new(("server-switch", index))
                                .secondary()
                                .small()
                                .map(|button| {
                                    if this_connecting {
                                        button.loading(true).label(t("Connecting..."))
                                    } else {
                                        button.icon("log-in").label(t("Switch"))
                                    }
                                })
                                .disabled(busy || is_current)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.connect_to(switch_url.clone(), false, window, cx)
                                })),
                        )
                        .child(
                            Button::new(("server-forget", index))
                                .ghost()
                                .size(ButtonSize::IconSm)
                                .icon("trash")
                                .tooltip(t("Forget server"))
                                .disabled(busy || is_current)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.forget(forget_url.clone(), window, cx)
                                })),
                        )
                        .into_any_element()
                }),
                12.,
                cx,
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().fs_xs().medium().child(t("Server address")))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .child(TextField::new(&self.url).disabled(busy)),
                            )
                            .child(
                                Button::new("server-add")
                                    .map(|button| {
                                        if busy && connecting.as_deref() == Some(typed.as_str()) {
                                            button.loading(true).label(t("Connecting..."))
                                        } else {
                                            button
                                                .icon("plus")
                                                .icon_size(16.)
                                                .label(t("Add server"))
                                        }
                                    })
                                    .disabled(busy || typed.is_empty())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let url = this.url.read(cx).value().to_string();
                                        this.connect_to(url, false, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(div().border_t_1().border_color(p.border).pt_4().child(list))
    }
}

impl Render for DesktopAppPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        sections()
            .child(
                subsection(
                    t("Servers"),
                    text(t("Add, switch between, or forget connected Alloy servers.")),
                    None,
                    cx,
                )
                .child(self.servers(cx)),
            )
            .child(
                subsection(
                    t("Startup & updates"),
                    text(t("Control launch behavior and desktop app updates.")),
                    None,
                    cx,
                )
                .child(setting_rows(
                    [
                        autostart::settings_rows(window, cx),
                        updater::settings_section(window, cx),
                    ],
                    cx,
                )),
            )
            .child(
                subsection(t("Diagnostics"), None, None, cx).child(setting_rows(
                    [Row::new(t("Desktop logs"))
                        .description(t(
                            "Host and recorder diagnostics are saved in alloy-desktop.log.",
                        ))
                        .control(
                            Button::new("open-logs")
                                .secondary()
                                .small()
                                .icon("folder-open")
                                .label(t("Open logs folder"))
                                .on_click(|_, _, cx| {
                                    log::logger().flush();
                                    cx.open_with_system(&AppState::get(cx).paths.logs);
                                }),
                        )
                        .into_any_element()],
                    cx,
                )),
            )
            .text_color(p.foreground)
    }
}

/// The root view, which swaps in the new server's shell.
fn alloy_app(window: &mut Window, cx: &App) -> Option<Entity<AlloyApp>> {
    let root = window.root::<gpui_kit::base::Root>().flatten()?;
    root.read(cx).view().clone().downcast::<AlloyApp>().ok()
}

/// `sameOrigin`: an address without a scheme never matches.
fn same_origin(server_url: &str, origin: &str) -> bool {
    match (Url::parse(server_url), Url::parse(origin)) {
        (Ok(left), Ok(right)) => left.origin() == right.origin(),
        _ => false,
    }
}
