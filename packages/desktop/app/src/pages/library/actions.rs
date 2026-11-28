//! What the library does to files on this device (`library-local-actions.ts`)
//! and its delete confirmation (`ConfirmDeleteDialog`,
//! `DeleteServerBackedDialog`).

use std::rc::Rc;

use anyhow::Result;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;

use super::data::{LibraryItem, LibraryStore, arg};
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::controls::Checkbox;
use crate::ui::dialog::{self, ModalView};
use crate::ui::toast;
use crate::ui::{Button, ButtonVariant, TextScale};

/// Shows a capture in the system file manager
/// (`recording.revealLibraryCapture`). The runtime resolves the id to a file
/// in the library, so only a known capture can be revealed.
pub fn reveal(id: String, cx: &App) {
    let Some(runtime) = Desktop::runtime(cx) else {
        return;
    };
    runtime::detach(async move {
        let folder = match runtime.reveal_path(id).await {
            Ok(path) => path.parent().map(|folder| folder.to_path_buf()),
            Err(error) => {
                log::warn!("Could not find the capture to reveal: {error}");
                None
            }
        };
        // Opening the folder is the closest portable stand-in for selecting
        // the file in it.
        if let Some(folder) = folder
            && let Err(error) = open::that_detached(&folder)
        {
            log::warn!("Could not open the capture folder: {error}");
        }
    });
}

/// Moves a capture to the trash, dropping it from the snapshot at once
/// (`deleteLocalLibraryCopy`).
pub fn delete_local_copy(id: String, cx: &mut App) -> impl Future<Output = Result<()>> + use<> {
    let task = Desktop::invoke("recording.deleteLibraryCapture", arg(&id), cx);
    let store = LibraryStore::global(cx).downgrade();
    let mut cx = cx.to_async();
    async move {
        task.await?;
        store
            .update(&mut cx, |store, cx| store.forget_capture(&id, cx))
            .ok();
        Ok(())
    }
}

/// Settles the local copy once its server clip is gone: trash it, or keep it
/// as a plain capture by clearing its link (`finishLocalClipDelete`).
pub fn finish_local_clip_delete(
    delete_local: bool,
    item: LibraryItem,
    server_id: String,
    cx: &mut App,
) -> impl Future<Output = ()> + use<> {
    let store = LibraryStore::global(cx).downgrade();
    let mut cx = cx.to_async();
    async move {
        if delete_local {
            let delete = cx.update(|cx| delete_local_copy(item.id.clone(), cx));
            let Err(error) = delete.await else { return };
            log::warn!("Failed to delete local clip copy after server delete: {error:#}");
            cx.update(|cx| {
                toast::error(
                    t("Clip deleted from server, but the local copy couldn't be removed"),
                    cx,
                )
            });
        }
        let patch = if item.uploaded_clip_id.as_deref() == Some(server_id.as_str()) {
            json!({ "id": item.id, "uploadedClipId": null })
        } else {
            json!({ "id": item.id })
        };
        let detach =
            cx.update(|cx| Desktop::invoke("recording.updateLibraryCapture", vec![patch], cx));
        if let Err(error) = detach.await {
            log::warn!("Failed to detach local clip link after server delete: {error:#}");
            if !delete_local {
                cx.update(|cx| {
                    toast::error(
                        t("Clip deleted from server, but the local sync link couldn't be cleared"),
                        cx,
                    )
                });
            }
        }
        store.update(&mut cx, |store, cx| store.refresh(cx)).ok();
    }
}

type Confirm = Rc<dyn Fn(bool, &mut Window, &mut App) -> Task<Result<(), String>>>;

/// A destructive confirm (`ConfirmDeleteDialog`) with a pending label and
/// an optional "also delete the local copy" box whose state reaches
/// `on_confirm`. A failure shows as a toast and leaves the dialog open to
/// try again, as `ui::dialog::ConfirmDialog` does.
pub struct DeleteDialog {
    title: SharedString,
    description: SharedString,
    confirm_label: SharedString,
    pending_label: SharedString,
    /// The local-copy checkbox: its label and whether it is ticked.
    local_choice: Option<(SharedString, bool)>,
    pending: bool,
    on_confirm: Confirm,
}

impl DeleteDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        title: SharedString,
        description: SharedString,
        confirm_label: SharedString,
        pending_label: SharedString,
        local_choice: Option<(SharedString, bool)>,
        on_confirm: impl Fn(bool, &mut Window, &mut App) -> Task<Result<(), String>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|_| Self {
            title,
            description,
            confirm_label,
            pending_label,
            local_choice,
            pending: false,
            on_confirm: Rc::new(on_confirm),
        });
        dialog::open(view, window, cx);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        let delete_local = self.local_choice.as_ref().is_some_and(|(_, on)| *on);
        let task = (self.on_confirm)(delete_local, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => dialog::close(cx.entity_id(), window, cx),
                Err(error) => {
                    this.pending = false;
                    toast::error(error, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl ModalView for DeleteDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        // Closing mid-delete would drop the outcome, including its error.
        !self.pending
    }
}

impl Render for DeleteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        let pending = self.pending;
        let label = if pending {
            self.pending_label.clone()
        } else {
            self.confirm_label.clone()
        };
        dialog::panel(384., cx)
            .rounded(px(12.))
            .border_color(p.border.opacity(0.8))
            .p_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().fs_base().medium().child(self.title.clone()))
                    .child(
                        div()
                            .fs_sm()
                            .text_color(p.foreground_dim)
                            .child(self.description.clone()),
                    ),
            )
            .when_some(self.local_choice.clone(), |this, (label, checked)| {
                this.child(
                    Checkbox::new("delete-local-copy", checked)
                        .label(label)
                        .disabled(pending)
                        .on_change({
                            let this = cx.entity().downgrade();
                            move |checked, _, cx| {
                                this.update(cx, |this, cx| {
                                    if let Some((_, on)) = &mut this.local_choice {
                                        *on = checked;
                                    }
                                    cx.notify();
                                })
                                .ok();
                            }
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("delete-cancel")
                            .outline()
                            .label(t("Cancel"))
                            .disabled(pending)
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("delete-confirm")
                            .variant(ButtonVariant::Destructive)
                            .label(label)
                            .disabled(pending)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}
