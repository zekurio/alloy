//! `ReactivateAccountPrompt`: a signed-in user whose account they disabled
//! themselves can reactivate it or sign out. The prompt cannot be dismissed
//! otherwise, as the session is useless while the account is disabled. A
//! failed request is a toast, and both buttons can be used again.

use gpui_kit::*;

use crate::app::{AlloyApp, AppState, connection_for};
use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::toast;
use crate::ui::{Button, TextScale};

/// Opens the prompt when the signed-in account is disabled.
pub fn prompt_if_disabled(app: WeakEntity<AlloyApp>, window: &mut Window, cx: &mut App) {
    let disabled = AppState::user(cx).is_some_and(|user| user.disabled_at.is_some());
    if !disabled || dialog::is_open::<ReactivatePrompt>(cx) {
        return;
    }
    let view = cx.new(|_| ReactivatePrompt { app, pending: None });
    dialog::open(view, window, cx);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Reactivate,
    SignOut,
}

pub struct ReactivatePrompt {
    app: WeakEntity<AlloyApp>,
    /// One request at a time locks both buttons.
    pending: Option<Action>,
}

impl ReactivatePrompt {
    fn reactivate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = AppState::get(cx).connection.clone() else {
            return;
        };
        if self.pending.is_some() {
            return;
        }
        self.pending = Some(Action::Reactivate);
        cx.notify();
        // The session now reads the account as active again.
        let request = runtime::io(async move {
            connection.api.reactivate_account().await?;
            connection_for(connection.api, connection.version)
                .await
                .map_err(anyhow::Error::msg)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            this.update_in(cx, |this, window, cx| {
                this.pending = None;
                match result {
                    Ok(connection) => {
                        dialog::close(cx.entity_id(), window, cx);
                        // Pages load again, now that the server serves them
                        // (`router.invalidate()`).
                        if let Some(app) = this.app.upgrade() {
                            app.update(cx, |app, cx| app.show_main(connection, window, cx));
                        }
                    }
                    Err(error) => {
                        log::warn!("Couldn't reactivate account: {error:#}");
                        toast::error(message(&error, "Couldn't reactivate account"), cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(app) = self.app.upgrade() else {
            return;
        };
        self.pending = Some(Action::SignOut);
        cx.notify();
        dialog::close(cx.entity_id(), window, cx);
        app.update(cx, |app, cx| app.sign_out(window, cx));
    }
}

/// The server's message (`errorMessage`), else `fallback`.
fn message(error: &anyhow::Error, fallback: &str) -> SharedString {
    let text = error.to_string();
    if text.trim().is_empty() {
        t(fallback)
    } else {
        t(&text)
    }
}

impl ModalView for ReactivatePrompt {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }
}

impl Render for ReactivatePrompt {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let pending = self.pending;
        // AlertDialogContent: max-w-sm, rounded-xl, p-4, gap-4.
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
                    .child(
                        div()
                            .fs_base()
                            .medium()
                            .child(t("Reactivate your account?")),
                    )
                    .child(div().fs_sm().text_color(p.foreground_dim).child(t(
                        "Your profile and clips are hidden while your account is disabled.",
                    ))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("reactivate-sign-out")
                            .outline()
                            .label(if pending == Some(Action::SignOut) {
                                t("Signing out…")
                            } else {
                                t("Sign out")
                            })
                            .disabled(pending.is_some())
                            .on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx))),
                    )
                    .child(
                        Button::new("reactivate-account")
                            .label(if pending == Some(Action::Reactivate) {
                                t("Reactivating…")
                            } else {
                                t("Reactivate account")
                            })
                            .disabled(pending.is_some())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reactivate(window, cx)),
                            ),
                    ),
            )
    }
}
