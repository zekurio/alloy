//! Settings › General (`GeneralPanel`): the language, and whether the server
//! may announce the user's clips (`ClipAnnouncementRow`).

use gpui_kit::*;

use crate::api::account::UserPatch;
use crate::app::AppState;
use crate::i18n::{self, Locale, t};
use crate::runtime;
use crate::settings::panel;
use crate::ui::controls::{Select, SelectOption, Switch, setting_rows};
use crate::ui::menu::Popup;
use crate::ui::toast;

pub struct GeneralPanel {
    locale_menu: Popup,
    /// The value an announcement change is saving, shown until it lands so a
    /// stale session can't flip the switch back.
    announcing: Option<bool>,
}

impl GeneralPanel {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            locale_menu: Popup::default(),
            announcing: None,
        }
    }

    /// Switches the language and redraws everything in it, as the web
    /// reloads the page.
    fn change_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale_menu.dismiss();
        if locale == i18n::locale() {
            cx.notify();
            return;
        }
        i18n::set_locale(locale);
        AppState::get(cx)
            .preferences
            .set_value("locale", &locale.code());
        crate::settings::relocalize(window, cx);
    }

    fn set_announcements(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.announcing = Some(enabled);
        let patch = UserPatch {
            clip_announcements_enabled: Some(enabled),
            ..UserPatch::default()
        };
        let task = runtime::io(async move { api.update_user(&patch).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.announcing = None;
                match result {
                    Ok(user) => super::apply_user(user, cx),
                    Err(error) => {
                        toast::error(panel::error_message(&error, "Couldn't save preference"), cx)
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for GeneralPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = i18n::locale();
        let (toggle, dismiss, select) = {
            let entity = cx.entity().downgrade();
            (entity.clone(), entity.clone(), entity)
        };
        let language = Select::new("locale", Some(locale), self.locale_menu.is_open())
            .width(px(160.))
            .options(
                Locale::ALL
                    .into_iter()
                    .map(|option| SelectOption::new(option, option.label())),
            )
            .on_toggle(move |_, cx| {
                toggle
                    .update(cx, |this, cx| {
                        this.locale_menu.toggle();
                        cx.notify();
                    })
                    .ok();
            })
            .on_dismiss(move |_, cx| {
                dismiss
                    .update(cx, |this, cx| {
                        this.locale_menu.dismiss();
                        cx.notify();
                    })
                    .ok();
            })
            .on_select(move |locale, window, cx| {
                select
                    .update(cx, |this, cx| this.change_locale(locale, window, cx))
                    .ok();
            });
        let mut rows = vec![
            panel::setting_row(t("Language"))
                .label()
                .description(t("Choose the language used by Alloy."))
                .control(language)
                .into_any_element(),
        ];
        if let Some(user) = AppState::user(cx) {
            let pending = self.announcing.is_some();
            let enabled = self.announcing.unwrap_or(user.clip_announcements_enabled);
            let entity = cx.entity().downgrade();
            rows.push(
                panel::setting_row(t("Announce my clips"))
                    .label()
                    .description(t(
                        "Let this server post your public clips to the webhooks it has configured.",
                    ))
                    .control(panel::inline_switch(
                        Switch::new("clip-announcements-enabled", enabled)
                            .disabled(pending)
                            .on_change(move |next, _, cx| {
                                entity
                                    .update(cx, |this, cx| this.set_announcements(next, cx))
                                    .ok();
                            }),
                    ))
                    .into_any_element(),
            );
        }
        panel::sections().child(
            panel::subsection(t("Preferences"), None, None, cx).child(setting_rows(rows, cx)),
        )
    }
}
