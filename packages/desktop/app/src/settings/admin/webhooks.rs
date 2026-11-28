//! Settings › Administration › Webhooks (`AdminWebhooksPanel`): the list
//! (`AdminWebhooksCard`, `AdminWebhookListRow`) and the create and edit
//! dialogs (`admin-webhook-dialogs.tsx`).

use std::collections::{HashMap, HashSet};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value, json};
use url::Url;

use super::error_text;
use crate::api::admin::{AdminWebhook, WebhookProvider};
use crate::app::AppState;
use crate::format::relative_time;
use crate::i18n::{t, tf};
use crate::runtime;
use crate::settings::panel::{
    Feedback, HasPopups, Popups, intro, list, list_empty, list_item_button, loading, options,
    select,
};
use crate::theme::ActivePalette;
use crate::ui::controls::{Switch, Tone, callout, field};
use crate::ui::dialog::{self, ConfirmDialog, ModalView};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, TextScale};

/// The name field's `maxLength`.
const NAME_MAX: usize = 80;

const PROVIDERS: [WebhookProvider; 3] = [
    WebhookProvider::Discord,
    WebhookProvider::Fluxer,
    WebhookProvider::Generic,
];

pub struct AdminWebhooksPanel {
    /// None while the first load runs.
    webhooks: Option<Result<Vec<AdminWebhook>, String>>,
    toggling: HashSet<String>,
    tests: HashMap<String, Feedback>,
}

impl AdminWebhooksPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            webhooks: None,
            toggling: HashSet::new(),
            tests: HashMap::new(),
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let task = runtime::io(async move { api.admin_webhooks().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(webhooks) => this.webhooks = Some(Ok(webhooks)),
                    // A failed refetch keeps the list on screen.
                    Err(error) if !matches!(this.webhooks, Some(Ok(_))) => {
                        this.webhooks = Some(Err(error_text(&error, "Couldn't load webhooks")))
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `setAdminWebhookCacheRow`.
    fn upsert(&mut self, webhook: AdminWebhook, cx: &mut Context<Self>) {
        if let Some(Ok(webhooks)) = &mut self.webhooks {
            match webhooks.iter_mut().find(|item| item.id == webhook.id) {
                Some(item) => *item = webhook,
                None => webhooks.insert(0, webhook),
            }
        }
        cx.notify();
    }

    fn set_enabled(&mut self, id: String, enabled: bool, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if !self.toggling.insert(id.clone()) {
            return;
        }
        cx.notify();
        let task = {
            let id = id.clone();
            runtime::io(async move {
                api.update_webhook(&id, &json!({ "enabled": enabled }))
                    .await
            })
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.toggling.remove(&id);
                match result {
                    Ok(webhook) => this.upsert(webhook, cx),
                    Err(error) => toast::error(error_text(&error, "Couldn't update webhook"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn send_test(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let task = {
            let id = id.clone();
            runtime::io(async move { api.test_webhook(&id).await })
        };
        let test = cx.spawn(async move |this, cx| {
            let result = match task.await {
                Ok(result) if result.ok => Ok(()),
                Ok(result) => Err(result
                    .error
                    .unwrap_or_else(|| t("Couldn't send test").to_string())),
                Err(error) => Err(error_text(&error, "Couldn't send test")),
            };
            this.update(cx, |this, cx| match &result {
                Ok(()) => this.load(cx),
                Err(error) => toast::error(error.clone(), cx),
            })
            .ok();
            result
        });
        Feedback::run(
            cx.weak_entity(),
            move |this: &mut Self| this.tests.entry(id.clone()).or_default(),
            test,
            cx,
        )
        .detach();
    }

    fn delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        ConfirmDialog::open(
            t("Delete this webhook?"),
            t(
                "It stops receiving announcements. Clips it already received are not re-sent if you add it back.",
            ),
            t("Delete"),
            true,
            move |_, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Err(t("Couldn't delete webhook").to_string()));
                };
                let id = id.clone();
                let task = runtime::io({
                    let id = id.clone();
                    async move { api.delete_webhook(&id).await }
                });
                let view = view.clone();
                cx.spawn(async move |cx| {
                    task.await
                        .map_err(|error| error_text(&error, "Couldn't delete webhook"))?;
                    view.update(cx, |this, cx| {
                        if let Some(Ok(webhooks)) = &mut this.webhooks {
                            webhooks.retain(|webhook| webhook.id != id);
                        }
                        cx.notify();
                    })
                    .ok();
                    Ok(())
                })
            },
            window,
            cx,
        );
    }

    /// `AdminWebhookListRow`.
    fn row(&self, index: usize, webhook: &AdminWebhook, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let id = webhook.id.clone();
        let feedback = self.tests.get(&webhook.id).cloned().unwrap_or_default();
        let status = if !webhook.enabled {
            t("Paused").into_any_element()
        } else if let Some(at) = &webhook.last_delivery_at {
            let time = relative_time(at);
            if webhook.consecutive_failures == 0 {
                tf("Delivered {time}", &[("time", &time)]).into_any_element()
            } else {
                let error = webhook.last_delivery_error.clone();
                div()
                    .id("delivery-status")
                    .text_color(p.danger)
                    .child(tf("Failed {time}", &[("time", &time)]))
                    .when_some(error, |this, error| {
                        this.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(error.clone())
                                .build(window, cx)
                        })
                    })
                    .into_any_element()
            }
        } else {
            t("Never used").into_any_element()
        };
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .when(!webhook.enabled, |this| this.opacity(0.6))
            .child(
                div()
                    .truncate()
                    .fs_base()
                    .semibold()
                    .child(webhook.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .fs_xs()
                    .text_color(p.foreground_dim)
                    .child(format!("{} · ", provider_label(webhook.provider)))
                    .child(status),
            );
        let (toggle_id, test_id, delete_id) = (id.clone(), id.clone(), id.clone());
        let toggle_view = cx.weak_entity();
        let actions = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div().mr(px(6.)).child(
                    Switch::new(("webhook-enabled", index), webhook.enabled)
                        .disabled(self.toggling.contains(&webhook.id))
                        .on_change(move |enabled, _, cx| {
                            toggle_view
                                .update(cx, |this, cx| {
                                    this.set_enabled(toggle_id.clone(), enabled, cx)
                                })
                                .ok();
                        }),
                ),
            )
            .child(
                Button::new(("webhook-test", index))
                    .ghost()
                    .size(ButtonSize::Icon)
                    .map(|button| match &feedback {
                        Feedback::Idle => button.icon("send").tooltip(t("Send test")),
                        Feedback::Pending => button.loading(true).tooltip(t("Sending...")),
                        Feedback::Success => button.icon("check").tooltip(t("Test delivered")),
                        Feedback::Error(_) => button.icon("circle-alert").tooltip(t("Try again")),
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.send_test(test_id.clone(), cx)),
                    ),
            )
            .child(
                Button::new(("webhook-delete", index))
                    .ghost()
                    .size(ButtonSize::Icon)
                    .icon("trash")
                    .tooltip(t("Delete webhook"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.delete(delete_id.clone(), window, cx)
                    })),
            );
        let view = cx.weak_entity();
        let edited = webhook.clone();
        list_item_button(
            ("webhook", index),
            content,
            Some(actions.into_any_element()),
            move |window, cx| WebhookDialog::open(Some(edited.clone()), view.clone(), window, cx),
            cx,
        )
        .into_any_element()
    }
}

impl Render for AdminWebhooksPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(webhooks) = &self.webhooks else {
            return loading(cx).into_any_element();
        };
        let view = cx.weak_entity();
        let body = match webhooks {
            Err(error) => callout(Tone::Danger, None, div().fs_xs().child(error.clone()), cx)
                .into_any_element(),
            Ok(webhooks) if webhooks.is_empty() => {
                list_empty(t("No webhooks yet"), cx).into_any_element()
            }
            Ok(webhooks) => {
                let webhooks = webhooks.clone();
                list(
                    webhooks
                        .iter()
                        .enumerate()
                        .map(|(index, webhook)| self.row(index, webhook, cx))
                        .collect::<Vec<_>>(),
                    cx,
                )
                .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(intro(
                div().fs_sm().child(t(
                    "Every public clip is announced once per webhook. Authors can opt out in their preferences.",
                )),
                Some(
                    Button::new("webhook-add")
                        .secondary()
                        .icon("plus")
                        .label(t("Add webhook"))
                        .on_click(move |_, window, cx| WebhookDialog::open(None, view.clone(), window, cx))
                        .into_any_element(),
                ),
                cx,
            ))
            .child(body)
            .into_any_element()
    }
}

/// `CreateWebhookDialog` and `EditWebhookDialog`: a new webhook, or the
/// name, endpoint and secret of `webhook`. URL and secret start blank when
/// editing: the stored URL may be masked and the secret never comes back,
/// so an empty field keeps what's stored.
struct WebhookDialog {
    webhook: Option<AdminWebhook>,
    panel: WeakEntity<AdminWebhooksPanel>,
    name: Entity<InputState>,
    url: Entity<InputState>,
    secret: Entity<InputState>,
    provider: WebhookProvider,
    popups: Popups,
    pending: bool,
    _subscriptions: Vec<Subscription>,
}

impl HasPopups for WebhookDialog {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl ModalView for WebhookDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl WebhookDialog {
    fn open(
        webhook: Option<AdminWebhook>,
        panel: WeakEntity<AdminWebhooksPanel>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            let name = cx.new(|cx| {
                let mut input = InputState::new(window, cx)
                    .validate(|text, _| text.chars().count() <= NAME_MAX);
                match &webhook {
                    Some(webhook) => input.set_value(webhook.name.clone(), window, cx),
                    None => input = input.placeholder(t("e.g. #clips")),
                }
                input
            });
            let url = cx.new(|cx| {
                let placeholder = match &webhook {
                    // The row doesn't show the stored URL, so the empty field
                    // is where it stays visible.
                    Some(webhook) => webhook.url.clone(),
                    None => url_placeholder(WebhookProvider::Discord).to_owned(),
                };
                InputState::new(window, cx).placeholder(placeholder)
            });
            let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
            let subscriptions = [&name, &url, &secret]
                .into_iter()
                .map(|input| {
                    cx.subscribe_in(input, window, |this: &mut Self, _, event, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => this.submit(window, cx),
                            InputEvent::Change => cx.notify(),
                            _ => {}
                        }
                    })
                })
                .collect();
            Self {
                webhook,
                panel,
                name,
                url,
                secret,
                provider: WebhookProvider::Discord,
                popups: Popups::default(),
                pending: false,
                _subscriptions: subscriptions,
            }
        });
        let focus = view.read(cx).name.read(cx).focus_handle(cx);
        dialog::open(view, window, cx);
        window.focus(&focus, cx);
    }

    fn provider(&self) -> WebhookProvider {
        self.webhook
            .as_ref()
            .map_or(self.provider, |webhook| webhook.provider)
    }

    /// The form's validity, which the web's submit button follows: the name
    /// and a new webhook's URL are required, and a URL must parse.
    fn ready(&self, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        let url = self.url.read(cx).value();
        let url = url.trim();
        !name.is_empty()
            && (self.webhook.is_some() || !url.is_empty())
            && (url.is_empty() || Url::parse(url).is_ok())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || !self.ready(cx) {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        let name = self.name.read(cx).value().trim().to_owned();
        let url = self.url.read(cx).value().trim().to_owned();
        let secret = self.secret.read(cx).value().to_string();
        let mut body = Map::new();
        body.insert("name".into(), name.into());
        if !url.is_empty() {
            body.insert("url".into(), url.into());
        }
        if self.provider() == WebhookProvider::Generic && !secret.is_empty() {
            body.insert("secret".into(), secret.into());
        }
        let edited = self.webhook.as_ref().map(|webhook| webhook.id.clone());
        let fallback = if edited.is_some() {
            "Couldn't save webhook"
        } else {
            "Couldn't create webhook"
        };
        if edited.is_none() {
            body.insert(
                "provider".into(),
                serde_json::to_value(self.provider).unwrap_or_default(),
            );
        }
        let body = Value::Object(body);
        let task = runtime::io(async move {
            match edited {
                Some(id) => api.update_webhook(&id, &body).await,
                None => api.create_webhook(&body).await,
            }
        });
        self.pending = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(webhook) => {
                        this.panel
                            .update(cx, |panel, cx| panel.upsert(webhook, cx))
                            .ok();
                        dialog::close(cx.entity_id(), window, cx);
                    }
                    Err(error) => toast::error(error_text(&error, fallback), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_provider(
        &mut self,
        provider: WebhookProvider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider = provider;
        self.url.update(cx, |input, cx| {
            input.set_placeholder(url_placeholder(provider), window, cx)
        });
        cx.notify();
    }
}

impl Render for WebhookDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = cx.entity_id();
        let provider = self.provider();
        let generic = provider == WebhookProvider::Generic;
        let (title, description) = match &self.webhook {
            Some(webhook) => (
                t("Edit webhook"),
                format!("{} · {}", provider_label(webhook.provider), webhook.url).into(),
            ),
            None => (
                t("New webhook"),
                t("Public clips are announced here as soon as they finish encoding."),
            ),
        };
        let secret_description = match &self.webhook {
            Some(webhook) if webhook.secret_set => t("Leave blank to keep the current secret."),
            _ => t("Used to sign each payload so your endpoint can verify it."),
        };
        let mut fields = vec![field(
            t("Name"),
            false,
            TextField::new(&self.name),
            None,
            None,
            cx,
        )];
        if self.webhook.is_none() {
            let view = cx.weak_entity();
            fields.push(field(
                t("Provider"),
                false,
                select("webhook-provider", Some(self.provider), &self.popups, cx)
                    .options(options(&PROVIDERS, |provider| provider_label(*provider)))
                    .width(relative(1.))
                    .on_select(move |provider, window, cx| {
                        view.update(cx, |this, cx| this.set_provider(provider, window, cx))
                            .ok();
                    }),
                Some(if generic {
                    t("Your endpoint receives a signed JSON payload.")
                } else {
                    tf(
                        "{provider} renders the clip link as a playable preview.",
                        &[("provider", &provider_label(provider))],
                    )
                }),
                None,
                cx,
            ));
        }
        fields.push(field(
            t("Endpoint URL"),
            false,
            TextField::new(&self.url),
            self.webhook
                .is_some()
                .then(|| t("Leave blank to keep the current URL.")),
            None,
            cx,
        ));
        if generic {
            fields.push(field(
                t("Signing secret"),
                false,
                TextField::new(&self.secret),
                Some(secret_description),
                None,
                cx,
            ));
        }
        dialog::panel(440., cx)
            .child(dialog::header(title, Some(description), cx))
            .child(dialog::body().flex().flex_col().gap_4().children(fields))
            .child(
                dialog::footer()
                    .child(
                        Button::new("webhook-cancel")
                            .ghost()
                            .label(t("Cancel"))
                            .disabled(self.pending)
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("webhook-save")
                            .map(|button| {
                                if self.pending {
                                    button.loading(true).label(t("Saving…"))
                                } else {
                                    button.label(t("Save"))
                                }
                            })
                            .disabled(self.pending || !self.ready(cx))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

/// `WEBHOOK_PROVIDER_LABELS`.
fn provider_label(provider: WebhookProvider) -> SharedString {
    match provider {
        WebhookProvider::Discord => t("Discord"),
        WebhookProvider::Fluxer => t("Fluxer"),
        WebhookProvider::Generic => t("Generic"),
    }
}

/// `WEBHOOK_URL_PLACEHOLDERS`.
fn url_placeholder(provider: WebhookProvider) -> &'static str {
    match provider {
        WebhookProvider::Discord => "https://discord.com/api/webhooks/…",
        WebhookProvider::Fluxer => "https://api.fluxer.app/webhooks/…",
        WebhookProvider::Generic => "https://example.com/hooks/alloy",
    }
}
