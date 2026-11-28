//! The administration group's panels, shown to admins, and what the config
//! panels share: the loaded runtime config (`AdminConfigProvider`,
//! `useAdminConfigMutation`), the wrapper that waits for it
//! (`withAdminConfig`), reset buttons (`ResetToDefaultButton`), and a form's
//! place in the save bar (`useSettingsSaveBar`).

pub mod authentication;
pub mod branding;
pub mod games;
pub mod transcoding;
pub mod upload_limits;
pub mod users;
pub mod webhooks;

use std::rc::Rc;

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reqwest::Method;
use serde_json::Value;

use crate::api::admin::AdminConfig;
use crate::app::AppState;
use crate::i18n::{t, tf};
use crate::runtime;
use crate::settings::panel::loading;
use crate::settings::save::{FormSnapshot, SettingsSave};
use crate::theme::{ActivePalette, AlloyTheme, ServerAccents};
use crate::ui::controls::{Select, Tone, callout};
use crate::ui::text_field::TextField;
use crate::ui::{Button, ButtonSize, TextScale};

/// Saves a form's edits; the save bar waits on the task.
type SaveForm<V> = fn(&mut V, &mut Window, &mut Context<V>) -> Task<Result<(), String>>;

/// The list search fields (`w-full sm:max-w-xs` in an auto-width row): they
/// shrink to the input's intrinsic width.
pub const SEARCH_WIDTH: f32 = 180.;

/// The runtime config the config panels read. A save replaces it with the
/// server's answer, so there's no shadow copy to keep in step.
#[derive(Default)]
struct AdminConfigStore {
    config: Option<Rc<AdminConfig>>,
    error: Option<String>,
    loading: bool,
}

impl Global for AdminConfigStore {}

pub fn config(cx: &App) -> Option<Rc<AdminConfig>> {
    cx.try_global::<AdminConfigStore>()?.config.clone()
}

/// Fetches the config again, as the web's query does when a panel mounts.
/// The loaded config stays up meanwhile.
pub fn load(cx: &mut App) {
    let Some(api) = AppState::api(cx) else { return };
    let store = cx.default_global::<AdminConfigStore>();
    if store.loading {
        return;
    }
    store.loading = true;
    let task = runtime::io(async move { api.admin_config().await });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let store = cx.default_global::<AdminConfigStore>();
            store.loading = false;
            match result {
                Ok(config) => {
                    store.config = Some(Rc::new(config));
                    store.error = None;
                }
                Err(error) => store.error = Some(error_text(&error, "Couldn't load settings")),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Calls `adopt` with each newly loaded or saved config, and now with the
/// current one. A panel's form takes it over while untouched.
pub fn observe<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    adopt: fn(&mut V, Rc<AdminConfig>, &mut Window, &mut Context<V>),
) {
    let mut seen = config(cx);
    if let Some(config) = seen.clone() {
        cx.defer_in(window, move |this, window, cx| {
            adopt(this, config, window, cx)
        });
    }
    cx.observe_global_in::<AdminConfigStore>(window, move |this, window, cx| {
        let Some(config) = self::config(cx) else {
            return;
        };
        if seen.as_ref().is_some_and(|seen| Rc::ptr_eq(seen, &config)) {
            return;
        }
        seen = Some(config.clone());
        adopt(this, config, window, cx);
    })
    .detach();
}

/// `useAdminConfigMutation`: saves part of the config (`section` is its
/// route) and adopts the server's answer. `auth_changed` also refreshes the
/// public auth config the rest of the app reads.
pub fn save(
    method: Method,
    section: &'static str,
    body: Value,
    auth_changed: bool,
    cx: &mut App,
) -> Task<Result<Rc<AdminConfig>, String>> {
    let Some(api) = AppState::api(cx) else {
        return Task::ready(Err(t("Couldn't save changes").to_string()));
    };
    let task = runtime::io(async move { api.update_admin_config(method, section, &body).await });
    cx.spawn(async move |cx| {
        let config = Rc::new(
            task.await
                .map_err(|error| error_text(&error, "Couldn't save changes"))?,
        );
        cx.update(|cx| {
            let store = cx.default_global::<AdminConfigStore>();
            store.config = Some(config.clone());
            store.error = None;
            if auth_changed {
                refresh_auth_config(cx);
            }
            cx.refresh_windows();
        });
        Ok(config)
    })
}

/// Reloads the public auth config, so sign-in options and the server's
/// accent colors follow a saved change right away.
pub fn refresh_auth_config(cx: &mut App) {
    let Some(api) = AppState::api(cx) else { return };
    let task = runtime::io(async move { api.auth_config().await });
    cx.spawn(async move |cx| {
        let Ok(auth) = task.await else { return };
        cx.update(|cx| {
            let accents = auth.accent_colors.clone().unwrap_or_default();
            AlloyTheme::update(cx, |theme| {
                theme.server_accents = ServerAccents {
                    light: accents.light,
                    dark: accents.dark,
                };
            });
            if let Some(connection) = cx.global_mut::<AppState>().connection.as_mut() {
                connection.auth = auth;
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// `withAdminConfig`'s loaded state: the note on where defaults come from,
/// above the panel.
pub fn frame(body: impl IntoElement, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(div().fs_xs().text_color(cx.palette().foreground_dim).child(t(
            "ALLOY_* environment variables override Alloy's defaults, and values saved here override both. Reset a field to return it to its default.",
        )))
        .child(body)
        .into_any_element()
}

/// `withAdminConfig` before the config has loaded: the load error, or a
/// spinner.
pub fn pending(cx: &App) -> AnyElement {
    match cx
        .try_global::<AdminConfigStore>()
        .and_then(|store| store.error.clone())
    {
        Some(error) => {
            callout(Tone::Danger, None, div().fs_xs().child(error), cx).into_any_element()
        }
        None => loading(cx).into_any_element(),
    }
}

/// `ResetToDefaultButton`: restores a setting to its default, the
/// environment's value or else Alloy's own. Nothing while it already is.
pub fn reset_button(
    id: impl Into<ElementId>,
    changed: bool,
    label: &str,
    disabled: bool,
    on_reset: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    changed.then(|| {
        Button::new(id)
            .ghost()
            .size(ButtonSize::IconSm)
            .icon("rotate-ccw")
            .tooltip(tf("Reset to default ({value})", &[("value", &label)]))
            .disabled(disabled)
            .on_click(move |_, window, cx| on_reset(window, cx))
            .into_any_element()
    })
}

/// `ResettableInput`: a text field with its reset button at the end.
pub fn resettable_input(state: &Entity<InputState>, reset: Option<AnyElement>) -> TextField {
    let field = TextField::new(state);
    match reset {
        Some(reset) => field.suffix(div().mr(px(-8.)).child(reset)),
        None => field,
    }
}

/// `ResettableSelectTrigger`: a select `width` wide with its reset button
/// beside the chevron.
pub fn resettable_select<K: Clone + PartialEq + 'static>(
    select: Select<K>,
    width: f32,
    reset: Option<AnyElement>,
) -> Div {
    div()
        .relative()
        .w(px(width))
        .child(select.width(relative(1.)))
        .when_some(reset, |this, reset| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_8()
                    .flex()
                    .items_center()
                    .child(reset),
            )
        })
}

/// A form's place in the shared save bar (`useSettingsSaveBar`). The view
/// syncs its state as it renders; the bar calls back into it to save or
/// discard.
pub struct SaveBarForm {
    id: SharedString,
    last: Option<FormSnapshot>,
}

impl SaveBarForm {
    pub fn new<V: 'static>(id: &'static str, cx: &mut Context<V>) -> Self {
        cx.on_release(move |_, cx| SettingsSave::unregister(id, cx))
            .detach();
        Self {
            id: id.into(),
            last: None,
        }
    }

    pub fn sync<V: 'static>(
        &mut self,
        snapshot: FormSnapshot,
        save: SaveForm<V>,
        discard: fn(&mut V, &mut Window, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        if self.last == Some(snapshot) {
            return;
        }
        self.last = Some(snapshot);
        let saver = cx.weak_entity();
        let discarder = saver.clone();
        SettingsSave::register(
            self.id.to_string(),
            snapshot,
            Rc::new(move |window, cx| {
                saver
                    .update(cx, |this, cx| save(this, window, cx))
                    .unwrap_or_else(|_| Task::ready(Ok(())))
            }),
            Rc::new(move |window, cx| {
                discarder
                    .update(cx, |this, cx| discard(this, window, cx))
                    .ok();
            }),
            cx,
        );
    }
}

/// A server asset (a game's artwork, an avatar) once downloaded; relative
/// URLs point at the selected server.
pub fn asset(url: Option<&str>, cx: &mut App) -> Option<std::sync::Arc<Image>> {
    let url = AppState::api(cx)?.resolve(url?);
    crate::images::remote(&url, cx)
}

/// The server's message, else the fallback.
pub fn error_text(error: &anyhow::Error, fallback: &str) -> String {
    crate::settings::desktop::message(&error.to_string(), fallback)
}
