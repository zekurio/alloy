//! The connect screen: enter a server, sign in through the browser, and
//! pick from saved servers. Ports the Electron shell's `src/connect`.

use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio::task::AbortHandle;

use crate::api::Api;
use crate::app::{AlloyApp, AppState, connection_for, open_connection};
use crate::i18n::t;
use crate::preferences::SavedServer;
use crate::session::{SessionStore, StoredSession};
use crate::theme::ActivePalette;
use crate::ui::text_field::TextField;
use crate::ui::toast::{Kind, Toast};
use crate::ui::{Button, ButtonVariant, TextScale};
use crate::{runtime, shell::logo};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionState {
    Idle,
    Connecting,
}

pub struct ConnectScreen {
    app: WeakEntity<AlloyApp>,
    url: Entity<InputState>,
    servers: Vec<SavedServer>,
    state: ConnectionState,
    attempt: Option<AbortHandle>,
    /// Bumped per attempt, so a cancelled attempt's result is ignored.
    generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl ConnectScreen {
    pub fn new(
        url: Option<String>,
        app: WeakEntity<AlloyApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let servers = AppState::get(cx).preferences.servers();
        let initial = url
            .or_else(|| servers.first().map(|server| server.server_url.clone()))
            .unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("alloy.example.com")
                .default_value(initial)
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.connect(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
        Self {
            app,
            url: input,
            servers,
            state: ConnectionState::Idle,
            attempt: None,
            generation: 0,
            _subscriptions: vec![subscription],
        }
    }

    fn url_value(&self, cx: &App) -> String {
        self.url.read(cx).value().trim().to_owned()
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url_value(cx);
        if url.is_empty() || self.state != ConnectionState::Idle {
            return;
        }
        self.state = ConnectionState::Connecting;
        self.generation += 1;
        let generation = self.generation;
        let sessions = AppState::get(cx).sessions.clone();
        let task = runtime::handle().spawn(connect_flow(url, sessions));
        self.attempt = Some(task.abort_handle());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.state = ConnectionState::Idle;
                this.attempt = None;
                cx.notify();
                match result {
                    Ok(Ok(connection)) => {
                        this.app
                            .update(cx, |app, cx| app.show_main(connection, window, cx))
                            .ok();
                    }
                    Ok(Err(message)) => show_error(&message, cx),
                    Err(error) if error.is_cancelled() => {}
                    Err(_) => show_error("Could not reach server.", cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(attempt) = self.attempt.take() {
            attempt.abort();
        }
        self.generation += 1;
        self.state = ConnectionState::Idle;
        Toast::new(Kind::Info, t("Server switch cancelled."))
            .key(NOTICE)
            .show(cx);
        cx.notify();
    }

    fn forget(&mut self, server_url: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = AppState::get(cx);
        state.sessions.remove(&server_url);
        self.servers = state.preferences.forget_server(&server_url);
        if self.url_value(cx) == server_url {
            self.url
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        Toast::new(
            Kind::Success,
            t("Saved login data removed from this device."),
        )
        .key(NOTICE)
        .show(cx);
        cx.notify();
    }
}

// Toasts replace themselves by key, so repeated failures never stack.
const NOTICE: &str = "desktop-connect-notice";

fn show_error(message: &str, cx: &mut App) {
    Toast::new(Kind::Error, t(message))
        .key("desktop-connect-error")
        .show(cx);
}

/// Validates the server, reuses a saved session when it still works, and
/// otherwise signs in through the browser.
pub(crate) async fn connect_flow(
    url: String,
    sessions: Arc<SessionStore>,
) -> Result<crate::app::Connection, String> {
    let server = alloy_desktop::server::Server::new(&url)?;
    let origin = server.origin.as_str().trim_end_matches('/').to_owned();
    if let Some(session) = sessions.get(&origin) {
        match open_connection(&origin, Some(session.token), sessions.clone()).await {
            Ok(connection) => return Ok(connection),
            Err(error) => log::info!("Saved session not usable, signing in: {error}"),
        }
    }
    let version = server.check_http().await?;
    let login = alloy_desktop::login::BrowserLogin::prepare(&server).await?;
    open::that_detached(login.authorize_url.as_str()).map_err(|error| {
        log::warn!("Could not open the sign-in page: {error}");
        "Could not open the sign-in page in your browser.".to_owned()
    })?;
    let token = login.finish(&server).await?;
    sessions.put(
        &origin,
        StoredSession {
            token: token.token().to_owned(),
            expires_at: token.cookie_expires_at(),
        },
    );
    let api = Api::new(server.origin.clone(), Some(token.token().to_owned()))
        .map_err(|error| error.to_string())?;
    connection_for(api, version).await
}

impl Render for ConnectScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let pending = self.state != ConnectionState::Idle;
        let has_url = !self.url_value(cx).is_empty();
        let servers = self.servers.clone();
        div()
            .id("connect")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .child(crate::shell::drag_region(cx))
            .child(
                div()
                    .absolute()
                    .top(px(32.))
                    .left(px(40.))
                    .child(logo(36., true, cx)),
            )
            .child(
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .px(px(40.))
                    .py(px(96.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .w_full()
                            .max_w(px(384.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .mb_5()
                                    .child(
                                        div()
                                            .fs_2xl()
                                            .semibold()
                                            .text_color(p.foreground)
                                            .child(t("Connect to Alloy")),
                                    )
                                    .child(
                                        div()
                                            .fs_sm()
                                            .text_color(p.foreground_muted)
                                            .child(t("Enter your server URL to authenticate the desktop app.")),
                                    ),
                            )
                            .child(TextField::new(&self.url).disabled(pending))
                            .when(pending, |this| {
                                this.child(div().fs_sm().text_color(p.foreground_muted).child(t(
                                    "A browser window may open to sign in. Return here once you're done.",
                                )))
                            })
                            .child(
                                div().mt_2().child(
                                    Button::new("connect")
                                        .full_width()
                                        .loading(pending)
                                        .disabled(pending || !has_url)
                                        .label(if pending { t("Connecting...") } else { t("Connect") })
                                        .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
                                ),
                            )
                            .when(pending, |this| {
                                this.child(
                                    div().flex().justify_center().child(
                                        Button::new("cancel")
                                            .ghost()
                                            .small()
                                            .label(t("Cancel"))
                                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                                    ),
                                )
                            })
                            .when(!servers.is_empty(), |this| {
                                this.child(
                                    div()
                                        .mt_4()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .fs_xs()
                                                .medium()
                                                .text_color(p.foreground_muted)
                                                .child(t("Saved servers")),
                                        )
                                        .children(servers.into_iter().enumerate().map(|(index, server)| {
                                            let select_url = server.server_url.clone();
                                            let forget_url = server.server_url.clone();
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .min_w_0()
                                                .child(
                                                    div().flex_1().min_w_0().child(
                                                        Button::new(("server", index))
                                                            .variant(ButtonVariant::Ghost)
                                                            .small()
                                                            .full_width()
                                                            .justify_start()
                                                            .disabled(pending)
                                                            .label(server.server_url.clone())
                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                let url = select_url.clone();
                                                                this.url.update(cx, |input, cx| {
                                                                    input.set_value(url, window, cx)
                                                                });
                                                            })),
                                                    ),
                                                )
                                                .child(
                                                    Button::new(("forget", index))
                                                        .ghost()
                                                        .small()
                                                        .disabled(pending)
                                                        .label(t("Forget"))
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.forget(forget_url.clone(), window, cx)
                                                        })),
                                                )
                                        })),
                                )
                            }),
                    ),
            )
    }
}
