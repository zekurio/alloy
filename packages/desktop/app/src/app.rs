//! The root view and app-wide state: which server is selected, who is
//! signed in, and whether the connect screen or the app shell is showing.

use std::sync::Arc;

use gpui_kit::*;

use crate::api::{Api, AuthConfig, ServerInfo, SessionUser};
use crate::connect::ConnectScreen;
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::paths::AppPaths;
use crate::preferences::Preferences;
use crate::runtime;
use crate::session::{SessionStore, StoredSession};
use crate::shell::Shell;
use crate::theme::{ActivePalette, AlloyTheme, ServerAccents};
use crate::ui::toast;
use crate::{images, ui};

/// The selected server and its signed-in user.
#[derive(Clone)]
pub struct Connection {
    pub api: Api,
    pub version: String,
    pub info: ServerInfo,
    pub auth: AuthConfig,
    pub user: SessionUser,
}

pub struct AppState {
    pub paths: AppPaths,
    pub preferences: Arc<Preferences>,
    pub sessions: Arc<SessionStore>,
    pub connection: Option<Connection>,
}

impl Global for AppState {}

impl AppState {
    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn api(cx: &App) -> Option<Api> {
        cx.global::<Self>()
            .connection
            .as_ref()
            .map(|connection| connection.api.clone())
    }

    pub fn user(cx: &App) -> Option<SessionUser> {
        cx.global::<Self>()
            .connection
            .as_ref()
            .map(|connection| connection.user.clone())
    }

    pub fn is_admin(cx: &App) -> bool {
        cx.global::<Self>()
            .connection
            .as_ref()
            .is_some_and(|connection| connection.user.role == crate::api::Role::Admin)
    }
}

/// Saves session renewals the server sends, and forgets a cleared session.
pub fn persist_tokens(api: &Api, sessions: Arc<SessionStore>) {
    let origin = api.origin_string();
    api.set_token_listener(move |update| match update {
        Some((token, expires_at)) => sessions.put(&origin, StoredSession { token, expires_at }),
        None => sessions.remove(&origin),
    });
}

enum Screen {
    Loading,
    Connect(Entity<ConnectScreen>),
    Main(Entity<Shell>),
}

pub struct AlloyApp {
    screen: Screen,
    _appearance: Option<Subscription>,
}

impl AlloyApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            AlloyTheme::set_system_appearance(window.appearance(), cx);
        });
        AlloyTheme::set_system_appearance(window.appearance(), cx);
        let mut app = Self {
            screen: Screen::Loading,
            _appearance: Some(appearance),
        };
        app.restore(window, cx);
        app
    }

    /// Reconnects to the last server with its saved session, else shows the
    /// connect screen.
    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A window reopened from the tray keeps the server it showed.
        if let Some(connection) = AppState::get(cx).connection.clone() {
            self.show_main(connection, window, cx);
            return;
        }
        let state = AppState::get(cx);
        let Some(url) = state.preferences.current_server() else {
            self.show_connect(None, window, cx);
            return;
        };
        let Some(session) = state.sessions.get(&url) else {
            self.show_connect(Some(url), window, cx);
            return;
        };
        let sessions = state.sessions.clone();
        let attempt = runtime::io(async move {
            Ok(open_connection(&url, Some(session.token), sessions)
                .await
                .map_err(|error| (url, error)))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = attempt.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(Ok(connection)) => this.show_main(connection, window, cx),
                Ok(Err((url, error))) => {
                    log::warn!("Could not restore the saved server: {error}");
                    this.show_connect(Some(url), window, cx);
                }
                Err(error) => {
                    log::warn!("Could not restore the saved server: {error:#}");
                    this.show_connect(None, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn show_connect(
        &mut self,
        url: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        ui::dialog::close_all(window, cx);
        cx.global_mut::<AppState>().connection = None;
        images::set_api(None, cx);
        Desktop::select_server(None, cx);
        let app = cx.entity().downgrade();
        let screen = cx.new(|cx| ConnectScreen::new(url, app, window, cx));
        self.screen = Screen::Connect(screen);
        cx.notify();
    }

    pub fn show_main(
        &mut self,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = cx.global::<AppState>();
        state
            .preferences
            .remember_server(&connection.api.origin_string(), &connection.version);
        persist_tokens(&connection.api, state.sessions.clone());
        images::set_api(Some(connection.api.clone()), cx);
        Desktop::select_server(Some(connection.api.origin().clone()), cx);
        let accents = connection.auth.accent_colors.clone().unwrap_or_default();
        AlloyTheme::update(cx, |theme| {
            theme.server_accents = ServerAccents {
                light: accents.light,
                dark: accents.dark,
            };
        });
        cx.global_mut::<AppState>().connection = Some(connection);
        crate::theme::sync::start(window, cx);
        let app = cx.entity().downgrade();
        let shell = cx.new(|cx| Shell::new(app.clone(), window, cx));
        self.screen = Screen::Main(shell);
        crate::reactivate::prompt_if_disabled(app, window, cx);
        cx.notify();
    }

    /// Signs out of the selected server and returns to the connect screen,
    /// even when the request fails.
    pub fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        runtime::detach(async move {
            if let Err(error) = api.sign_out().await {
                log::warn!("Sign-out request failed: {error:#}");
            }
        });
        self.leave_session(window, cx);
    }

    /// The account menu's sign-out (`completeSignOutFlow`): a failed request
    /// keeps the session and says so.
    pub fn try_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let task = runtime::io(async move { api.sign_out().await });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.leave_session(window, cx),
                Err(error) => {
                    log::warn!("Sign-out failed: {error:#}");
                    toast::error(t("Couldn't sign out"), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Forgets the selected server's session and returns to the connect
    /// screen.
    fn leave_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let origin = api.origin_string();
        cx.global::<AppState>().sessions.remove(&origin);
        self.show_connect(Some(origin), window, cx);
    }
}

/// Checks the server and the session; a missing or rejected session fails
/// so the caller can sign in.
pub async fn open_connection(
    url: &str,
    token: Option<String>,
    sessions: Arc<SessionStore>,
) -> Result<Connection, String> {
    let server = alloy_desktop::server::Server::new(url)?;
    let version = server.check_http().await?;
    let api = Api::new(server.origin.clone(), token).map_err(|error| error.to_string())?;
    persist_tokens(&api, sessions);
    connection_for(api, version).await
}

pub async fn connection_for(api: Api, version: String) -> Result<Connection, String> {
    let (info, auth, session) =
        futures::try_join!(api.server_info(), api.auth_config(), api.session())
            .map_err(|error| error.to_string())?;
    let user = session
        .ok_or_else(|| "No saved Alloy session was found.".to_owned())?
        .user;
    Ok(Connection {
        api,
        version,
        info,
        auth,
        user,
    })
}

impl Render for AlloyApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        // The window's Root draws the frame and the rounded corners around
        // this; dialogs and toasts are layers of their own.
        div()
            .relative()
            .size_full()
            .bg(p.background)
            .text_color(p.foreground)
            .font_family(crate::theme::FONT_SANS)
            .font_features(crate::theme::sans_features())
            .text_size(px(14.))
            .line_height(px(20.))
            .child(match &self.screen {
                Screen::Loading => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::spinner(20., p.foreground_dim))
                    .into_any_element(),
                Screen::Connect(screen) => screen.clone().into_any_element(),
                Screen::Main(shell) => shell.clone().into_any_element(),
            })
            .child(ui::dialog::layer(cx))
            .child(ui::toast::layer(cx))
    }
}
