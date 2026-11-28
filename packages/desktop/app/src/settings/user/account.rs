//! Settings › Account (`AccountPanel`): sign-in methods, sessions
//! (`SessionsCard`), and the danger zone (`DangerZoneCard`).
//!
//! Passkeys and linked accounts belong to the server's web address, so the
//! desktop app sends them to the browser (`DesktopSecuritySettings`) as the
//! web app's desktop branch does.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::account::AuthSession;
use crate::app::AppState;
use crate::components::feedback::{FeedbackLabels, FeedbackState, feedback_button};
use crate::i18n::{t, tf};
use crate::settings::panel;
use crate::theme::ActivePalette;
use crate::ui::controls::{Tone, badge, callout, setting_rows};
use crate::ui::dialog::ConfirmDialog;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, RADIUS_MD, TextScale, icon};
use crate::{format, runtime, shell};

/// The server moves a session's last-seen time at most hourly, so anything
/// more recent only says "within the last hour".
const LAST_SEEN_PRECISION: time::Duration = time::Duration::hours(1);

enum Sessions {
    Loading,
    Loaded(Vec<AuthSession>),
    Failed(SharedString),
}

pub struct AccountPanel {
    sessions: Sessions,
    generation: u64,
    disabled_at: Option<String>,
    reactivate: FeedbackState,
    _activation: Subscription,
}

impl AccountPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Coming back from the browser, or from another app that signed in,
        // shows the current list, as the web refetches on focus.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.load_sessions(cx);
            }
        });
        let mut panel = Self {
            sessions: Sessions::Loading,
            generation: 0,
            disabled_at: AppState::user(cx).and_then(|user| user.disabled_at),
            reactivate: FeedbackState::Idle,
            _activation: activation,
        };
        panel.load_sessions(cx);
        panel
    }

    fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.generation += 1;
        let generation = self.generation;
        let task = runtime::io(async move { api.auth_sessions().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(sessions) => this.sessions = Sessions::Loaded(sessions),
                    // A failed refetch keeps the list it has, as a query does.
                    Err(error) => {
                        if !matches!(this.sessions, Sessions::Loaded(_)) {
                            this.sessions = Sessions::Failed(panel::error_message(
                                &error,
                                "Couldn't load sessions",
                            ));
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn retry_sessions(&mut self, cx: &mut Context<Self>) {
        self.sessions = Sessions::Loading;
        self.load_sessions(cx);
        cx.notify();
    }

    /// A confirm dialog whose action is `run` on the API; the session list
    /// refetches whether it worked or not.
    #[allow(clippy::too_many_arguments)]
    fn confirm_session_action<F, Fut>(
        &mut self,
        title: SharedString,
        description: SharedString,
        confirm: SharedString,
        fallback: &'static str,
        run: F,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Fn(crate::api::Api) -> Fut + 'static,
        Fut: std::future::Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let panel = cx.entity().downgrade();
        ConfirmDialog::open_with_pending(
            title,
            description,
            confirm,
            Some(t("Signing out…")),
            true,
            move |_, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Ok(()));
                };
                let task = runtime::io(run(api));
                let panel = panel.clone();
                cx.spawn(async move |cx| {
                    let result = task.await;
                    cx.update(|cx| panel.update(cx, |panel, cx| panel.load_sessions(cx)).ok());
                    result.map_err(|error| panel::error_message(&error, fallback).to_string())
                })
            },
            window,
            cx,
        );
    }

    fn revoke(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_session_action(
            t("Sign out this session?"),
            t("That device will need to sign in again."),
            t("Sign out"),
            "Couldn't sign out session",
            move |api| {
                let id = id.clone();
                async move { api.revoke_session(&id).await }
            },
            window,
            cx,
        );
    }

    fn revoke_others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_session_action(
            t("Sign out of all other sessions?"),
            t("Every other browser and desktop app will need to sign in again."),
            t("Sign out others"),
            "Couldn't sign out other sessions",
            |api| async move { api.revoke_other_sessions().await },
            window,
            cx,
        );
    }

    /// Disabling and deleting end in signing out (`completeAccountExitFlow`).
    fn confirm_exit(&mut self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (title, description, confirm, pending) = if delete {
            (
                t("Delete your account?"),
                t("This can't be undone."),
                t("Delete account"),
                t("Deleting..."),
            )
        } else {
            (
                t("Disable your account?"),
                t("Your profile and clips will be hidden until you sign back in and reactivate."),
                t("Disable account"),
                t("Disabling..."),
            )
        };
        ConfirmDialog::open_with_pending(
            title,
            description,
            confirm,
            Some(pending),
            delete,
            move |window, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Ok(()));
                };
                let task = runtime::io(async move {
                    if delete {
                        api.delete_account().await
                    } else {
                        api.disable_account().await.map(|_| ())
                    }
                });
                window.spawn(cx, async move |cx| match task.await {
                    Ok(()) => {
                        cx.update(shell::sign_out).ok();
                        Ok(())
                    }
                    Err(error) => Err(panel::error_message(
                        &error,
                        if delete {
                            "Something went wrong"
                        } else {
                            "Couldn't disable account"
                        },
                    )
                    .to_string()),
                })
            },
            window,
            cx,
        );
    }

    fn reactivate(&mut self, cx: &mut Context<Self>) {
        if self.reactivate == FeedbackState::Pending {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        self.reactivate = FeedbackState::Pending;
        let task = runtime::io(async move { api.reactivate_account().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.disabled_at = None;
                        this.reactivate = FeedbackState::Idle;
                        super::refresh_session(cx);
                    }
                    Err(error) => {
                        this.reactivate = FeedbackState::Error;
                        toast::error(
                            panel::error_message(&error, "Couldn't reactivate account"),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_security(&self, cx: &App) -> impl IntoElement {
        let p = cx.palette();
        let url = AppState::api(cx).map(|api| api.url("/settings/account").to_string());
        callout(
            Tone::Neutral,
            Some("external-link"),
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .child(
                            div()
                                .medium()
                                .child(t("Manage sign-in methods in a browser")),
                        )
                        .child(div().mt(px(4.)).fs_xs().text_color(p.foreground_muted).child(t(
                            "Passkeys and linked accounts stay tied to your server's web address.",
                        ))),
                )
                .child(
                    Button::new("open-security-settings")
                        .outline()
                        .small()
                        .label(t("Open security settings"))
                        .on_click(move |_, _, _| {
                            if let Some(url) = &url
                                && let Err(error) = open::that_detached(url)
                            {
                                log::warn!("Could not open the browser: {error}");
                            }
                        }),
                ),
            cx,
        )
    }

    fn render_sessions(&self, cx: &mut Context<Self>) -> AnyElement {
        let sessions = match &self.sessions {
            Sessions::Loading => return div().into_any_element(),
            Sessions::Loaded(sessions) => Some(sessions),
            Sessions::Failed(_) => None,
        };
        let has_others = sessions.is_some_and(|sessions| sessions.iter().any(|s| !s.current));
        let action = has_others.then(|| {
            Button::new("revoke-other-sessions")
                .secondary()
                .icon("log-out")
                .label(t("Sign out other sessions"))
                .on_click(cx.listener(|this, _, window, cx| this.revoke_others(window, cx)))
                .into_any_element()
        });
        let subsection = panel::subsection(
            t("Sessions"),
            panel::text(t("Browsers and desktop apps signed in to your account.")),
            action,
            cx,
        );
        let body = match (&self.sessions, sessions) {
            (_, Some(sessions)) => {
                let now = time::OffsetDateTime::now_utc();
                let rows: Vec<AnyElement> = sessions
                    .iter()
                    .map(|session| self.render_session(session, now, cx))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .when(!rows.is_empty(), |this| this.child(panel::list(rows, cx)))
                    .when(!has_others, |this| {
                        this.child(
                            div()
                                .fs_xs()
                                .text_color(cx.palette().foreground_dim)
                                .child(t("You're not signed in anywhere else.")),
                        )
                    })
            }
            (Sessions::Failed(message), None) => div().child(panel::load_error(
                message.clone(),
                cx.listener(|this, _, _, cx| this.retry_sessions(cx)),
                cx,
            )),
            _ => div(),
        };
        subsection.child(body).into_any_element()
    }

    fn render_session(
        &self,
        session: &AuthSession,
        now: time::OffsetDateTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette();
        let desktop = session.client_kind == "desktop";
        let glyph = if desktop {
            "monitor"
        } else if matches!(session.os.as_deref(), Some("Android" | "iOS")) {
            "smartphone"
        } else {
            "globe"
        };
        let details: Vec<String> = [
            desktop.then(|| t("Desktop app").to_string()),
            Some(session_activity(session, now)),
            session.ip_address.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let id = session.id.clone();
        panel::list_item()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(p.border)
                    .child(icon(glyph).size(px(16.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .truncate()
                                    .fs_sm()
                                    .medium()
                                    .child(session_title(session)),
                            )
                            .when(session.current, |this| {
                                this.child(badge(t("This device"), Tone::Accent, cx))
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .fs_xs()
                            .text_color(p.foreground_dim)
                            .child(details.join(" · ")),
                    ),
            )
            .when(!session.current, |this| {
                this.child(
                    Button::new(SharedString::from(format!("revoke-{}", session.id)))
                        .ghost()
                        .size(ButtonSize::IconSm)
                        .icon("log-out")
                        .tooltip(t("Sign out this session"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.revoke(id.clone(), window, cx)
                        })),
                )
            })
            .into_any_element()
    }

    fn render_danger_zone(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let disable_row = match &self.disabled_at {
            Some(_) => panel::setting_row(t("Reactivate account"))
                .description(t("Make your profile and clips visible again."))
                .control(
                    feedback_button(
                        Button::new("reactivate-account").secondary().small(),
                        self.reactivate,
                        FeedbackLabels::new(t("Reactivate"))
                            .icon("rotate-ccw")
                            .pending(t("Reactivating..."))
                            .error(t("Try again")),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.reactivate(cx))),
                ),
            None => panel::setting_row(t("Disable account"))
                .description(t(
                    "Hide your profile and clips until you reactivate your account.",
                ))
                .control(
                    Button::new("disable-account")
                        .secondary()
                        .small()
                        .icon("eye-off")
                        .label(t("Disable"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.confirm_exit(false, window, cx)),
                        ),
                ),
        };
        let delete_row = panel::setting_row(t("Delete account"))
            .description(t(
                "Permanently removes your account and clips. Can't be undone.",
            ))
            .control(
                Button::new("delete-account")
                    .danger()
                    .small()
                    .icon("trash")
                    .label(t("Delete account"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.confirm_exit(true, window, cx)),
                    ),
            );
        panel::subsection(
            t("Danger zone"),
            panel::text(t("Actions here affect your whole account.")),
            None,
            cx,
        )
        .child(setting_rows(
            [
                disable_row.into_any_element(),
                delete_row.into_any_element(),
            ],
            cx,
        ))
    }
}

impl Render for AccountPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        panel::sections()
            .child(self.render_security(cx))
            .child(self.render_sessions(cx))
            .child(self.render_danger_zone(cx))
    }
}

fn session_title(session: &AuthSession) -> SharedString {
    if session.client_kind == "desktop" {
        return session
            .device_name
            .clone()
            .map(SharedString::from)
            .unwrap_or_else(|| t("Alloy Desktop"));
    }
    match (&session.browser, &session.os) {
        (Some(browser), Some(os)) => tf("{browser} on {os}", &[("browser", browser), ("os", os)]),
        (Some(name), None) | (None, Some(name)) => name.clone().into(),
        (None, None) => t("Unknown browser"),
    }
}

fn session_activity(session: &AuthSession, now: time::OffsetDateTime) -> String {
    if session.current {
        return t("Active now").to_string();
    }
    match format::parse_date(&session.last_seen_at) {
        Some(seen) if now - seen < LAST_SEEN_PRECISION => {
            t("Active within the last hour").to_string()
        }
        _ => tf(
            "Last active {time}",
            &[("time", &format::relative_time(&session.last_seen_at))],
        )
        .to_string(),
    }
}
