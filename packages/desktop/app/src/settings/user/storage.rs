//! Settings › Storage (`StoragePanel`): the quota (`StorageQuota`), and
//! downloading or deleting every clip (`ClipDataCard`).

use gpui_kit::*;

use crate::api::StorageUsage;
use crate::app::AppState;
use crate::components::feedback::{FeedbackLabels, FeedbackState, feedback_button};
use crate::i18n::{t, tf};
use crate::settings::panel;
use crate::theme::ActivePalette;
use crate::ui::controls::setting_rows;
use crate::ui::dialog::ConfirmDialog;
use crate::ui::toast;
use crate::ui::{Button, TextScale};
use crate::{format, pages, runtime};

pub struct StoragePanel {
    usage: Option<StorageUsage>,
    download: FeedbackState,
}

impl StoragePanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut panel = Self {
            usage: None,
            download: FeedbackState::Idle,
        };
        panel.load_usage(cx);
        panel
    }

    fn load_usage(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let task = runtime::io(async move { api.storage().await });
        cx.spawn(async move |this, cx| {
            match task.await {
                Ok(usage) => this
                    .update(cx, |this, cx| {
                        this.usage = Some(usage);
                        cx.notify();
                    })
                    .ok(),
                Err(error) => {
                    log::warn!("Could not load storage usage: {error:#}");
                    None
                }
            };
        })
        .detach();
    }

    /// Asks where to save the zip, then streams it there. The browser's
    /// download shelf shows a download's progress; here the button does.
    fn download_all(&mut self, cx: &mut Context<Self>) {
        if self.download == FeedbackState::Pending {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        let directory = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let date = time::OffsetDateTime::now_utc().date();
        let name = format!("alloy-clips-{date}.zip");
        let target = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |this, cx| {
            let path = match target.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    log::warn!("Could not open the save dialog: {error:#}");
                    this.update(cx, |this, cx| {
                        this.download = FeedbackState::Error;
                        toast::error(t("Couldn't start download"), cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                this.download = FeedbackState::Pending;
                cx.notify();
            })
            .ok();
            let result = runtime::io(async move { api.download_all_clips(&path).await }).await;
            this.update(cx, |this, cx| {
                this.download = match result {
                    Ok(()) => FeedbackState::Idle,
                    Err(error) => {
                        log::warn!("Clip download failed: {error:#}");
                        toast::error(panel::error_message(&error, "Couldn't start download"), cx);
                        FeedbackState::Error
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.entity().downgrade();
        ConfirmDialog::open_with_pending(
            t("Delete all clips?"),
            t("This permanently removes every clip you uploaded."),
            t("Delete clips"),
            Some(t("Deleting...")),
            true,
            move |_, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Ok(()));
                };
                let task = runtime::io(async move { api.delete_all_clips().await });
                let panel = panel.clone();
                cx.spawn(async move |cx| {
                    let result = task.await;
                    // Batches that finished before a failure are gone too, so
                    // every clip list and the usage are stale either way.
                    cx.update(|cx| {
                        pages::invalidate_clips(cx);
                        panel.update(cx, |panel, cx| panel.load_usage(cx)).ok();
                    });
                    result.map_err(|error| {
                        panel::error_message(&error, "Couldn't delete clips").to_string()
                    })
                })
            },
            window,
            cx,
        );
    }

    fn render_quota(&self, cx: &App) -> impl IntoElement {
        let p = cx.palette();
        let used = self.usage.as_ref().map_or(0, |usage| usage.used_bytes);
        let quota = self.usage.as_ref().and_then(|usage| usage.quota_bytes);
        let ratio = match quota {
            Some(quota) if quota > 0 => (used as f64 / quota as f64).min(1.),
            _ => 0.,
        };
        let percent = (ratio * 100.).round() as f32 / 100.;
        let tone = match quota {
            Some(_) if ratio >= 0.95 => Some(p.danger),
            Some(_) if ratio >= 0.8 => Some(p.warning),
            _ => None,
        };
        let label: SharedString = match quota {
            None => tf("{used} used", &[("used", &format::bytes(used))]),
            Some(quota) => format!("{} / {}", format::bytes(used), format::bytes(quota)).into(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .min_w_0()
                            .child(div().fs_sm().medium().child(t("Storage")))
                            .child(
                                div()
                                    .mt(px(2.))
                                    .fs_xs()
                                    .text_color(p.foreground_dim)
                                    .child(t(
                                        "Source clips count toward your quota. Encoded copies do not.",
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .fs_sm()
                            .text_color(tone.unwrap_or(p.foreground))
                            .child(label),
                    ),
            )
            .child(
                div()
                    .h(px(3.))
                    .w_full()
                    .overflow_hidden()
                    .rounded_full()
                    .bg(p.border)
                    .child(
                        div()
                            .h_full()
                            .w(relative(percent))
                            .bg(tone.unwrap_or(p.accent)),
                    ),
            )
    }
}

impl Render for StoragePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let download = feedback_button(
            Button::new("download-clips").secondary().small(),
            self.download,
            FeedbackLabels::new(t("Download"))
                .icon("download")
                .error(t("Try again")),
        )
        .on_click(cx.listener(|this, _, _, cx| this.download_all(cx)));
        let delete = Button::new("delete-clips")
            .danger()
            .small()
            .icon("trash")
            .label(t("Delete clips"))
            .on_click(cx.listener(|this, _, window, cx| this.confirm_delete(window, cx)));
        panel::sections()
            .child(
                panel::subsection(t("Storage"),
                    panel::text(t("How much of your quota your clips are using.")),
                    None,
                    cx,
                )
                .child(self.render_quota(cx)),
            )
            .child(
                panel::subsection(t("Clips"), None, None, cx).child(setting_rows(
                    [
                        panel::setting_row(t("Download clips"))
                            .description(t(
                                "Download a zip archive with the original files for your clips.",
                            ))
                            .control(download)
                            .into_any_element(),
                        panel::setting_row(t("Delete clips"))
                            .description(t(
                                "Permanently removes every clip you uploaded. This can't be undone.",
                            ))
                            .control(delete)
                            .into_any_element(),
                    ],
                    cx,
                )),
            )
    }
}
