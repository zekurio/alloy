//! Importing a file into the desktop library (`useImportClipAction`,
//! `ImportClipDetailsDialog`): the desktop's Upload button. The host stages
//! the picked file where it is; the dialog asks for a title and a game, and
//! committing copies it into the library and opens it in the editor.

use alloy_desktop::capture_library::StagedImport;
use anyhow::anyhow;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;

use crate::api::GameRef;
use crate::components::game_picker::{
    GameCombobox, GameComboboxEvent, GameComboboxStyle, game_icon_url,
};
use crate::components::metadata::{CLIP_TITLE_MAX, normalize_title};
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::router::Route;
use crate::settings::panel::error_message;
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::text_field::TextField;
use crate::ui::{Button, RADIUS_LG, RADIUS_MD, TextScale, icon_sized, toast};
use crate::{format, runtime, shell};

/// The import action's progress, shared by the Upload button and the
/// details dialog (`ImportClipAction`). Failures show as toasts.
#[derive(Default)]
pub(super) struct ImportState {
    pub picking: bool,
    pub committing: bool,
}

impl Global for ImportState {}

impl ImportState {
    pub fn pending(cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|state| state.picking || state.committing)
    }
}

/// Picks a file, stages it with the host, and opens the details dialog.
pub(super) fn start(window: &mut Window, cx: &mut App) {
    // A staged pick waits in the details dialog.
    if dialog::is_open::<ImportClipDialog>(cx) {
        return;
    }
    let state = cx.default_global::<ImportState>();
    if state.picking || state.committing {
        return;
    }
    state.picking = true;
    let pick = super::pick_file(t("Import media"), cx);
    let runtime = Desktop::runtime(cx);
    window
        .spawn(cx, async move |cx| {
            let result = async {
                let Some(path) = pick.await? else {
                    return Ok(None);
                };
                let runtime =
                    runtime.ok_or_else(|| anyhow!("The desktop recorder is not running."))?;
                let staged = runtime::io(async move {
                    runtime
                        .stage_import(path)
                        .await
                        .map_err(|error| anyhow!(error))
                })
                .await?;
                anyhow::Ok(Some(serde_json::from_value::<StagedImport>(staged)?))
            }
            .await;
            cx.update(|window, cx| {
                let state = cx.global_mut::<ImportState>();
                state.picking = false;
                match result {
                    Ok(Some(staged)) => {
                        let view = cx.new(|cx| ImportClipDialog::new(staged, window, cx));
                        dialog::open(view, window, cx);
                    }
                    Ok(None) => {}
                    Err(error) => toast::error(error_message(&error, "Could not import clip."), cx),
                }
            })
            .ok();
        })
        .detach();
}

/// `ImportClipDetailsDialog` with its form (`ImportClipForm`).
struct ImportClipDialog {
    staged: StagedImport,
    title: Entity<InputState>,
    game: Entity<GameCombobox>,
    game_value: Option<GameRef>,
    /// Missing fields are flagged once the user tries to import.
    submitted: bool,
    /// The library took the file, so closing keeps it.
    committed: bool,
    _subscriptions: Vec<Subscription>,
}

impl ImportClipDialog {
    fn new(staged: StagedImport, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Untitled"))
                .default_value(staged.title.clone())
                .validate(|value, _| value.chars().count() <= CLIP_TITLE_MAX)
        });
        let game = cx.new(|cx| {
            GameCombobox::new(
                None,
                t("Search game..."),
                GameComboboxStyle::Field,
                true,
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(&title, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                _ => {}
            }),
            cx.subscribe(&game, |this, game, event, cx| {
                if let GameComboboxEvent::Change(value) = event {
                    this.game_value = value.as_deref().cloned();
                    let invalid = this.submitted && this.game_value.is_none();
                    game.update(cx, |game, cx| game.set_invalid(invalid, cx));
                    cx.notify();
                }
            }),
            // However the dialog closes, an uncommitted pick is dropped.
            cx.on_release(|this, cx| {
                if !this.committed {
                    discard(&this.staged.id, cx);
                }
            }),
            cx.observe_global::<ImportState>(|this, cx| {
                let pending = cx.global::<ImportState>().committing;
                this.title
                    .update(cx, |title, cx| title.set_disabled(pending, cx));
                this.game
                    .update(cx, |game, cx| game.set_disabled(pending, cx));
                cx.notify();
            }),
        ];
        Self {
            staged,
            title,
            game,
            game_value: None,
            submitted: false,
            committed: false,
            _subscriptions: subscriptions,
        }
    }

    fn title_value(&self, cx: &App) -> String {
        normalize_title(&self.title.read(cx).value())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submitted = true;
        let invalid_game = self.game_value.is_none();
        self.game
            .update(cx, |game, cx| game.set_invalid(invalid_game, cx));
        cx.notify();
        let title = self.title_value(cx);
        let state = cx.global_mut::<ImportState>();
        let (Some(game), false, false) =
            (self.game_value.clone(), title.is_empty(), state.committing)
        else {
            return;
        };
        state.committing = true;
        let commit = Desktop::invoke(
            "recording.commitStagedLibraryImport",
            vec![json!({
                "id": self.staged.id,
                "title": title,
                "gameName": game.name,
                // The host stores an absolute URL.
                "gameIconUrl": game_icon_url(&game, cx),
            })],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = commit.await;
            this.update_in(cx, |this, window, cx| {
                let state = cx.global_mut::<ImportState>();
                state.committing = false;
                match result {
                    Ok(value) => {
                        this.committed = true;
                        cx.global_mut::<Desktop>().library_revision += 1;
                        dialog::close(cx.entity_id(), window, cx);
                        match value.get("id").and_then(|id| id.as_str()) {
                            Some(id) => shell::navigate(
                                Route::LibraryCapture { id: id.to_owned() },
                                window,
                                cx,
                            ),
                            None => log::warn!("[import] The committed capture has no id."),
                        }
                    }
                    // A failed commit stays staged for another try.
                    Err(error) => toast::error(error_message(&error, "Could not import clip."), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !ImportState::pending(cx) {
            dialog::close(cx.entity_id(), window, cx);
        }
    }

    /// `StagedImportSummary`: the file's type, name, size, length, and
    /// dimensions.
    fn summary(&self, cx: &App) -> Div {
        let p = cx.palette().clone();
        let staged = &self.staged;
        let details: Vec<String> = [
            Some(format::bytes(staged.size_bytes)),
            staged
                .duration_ms
                .filter(|ms| *ms > 0)
                .map(format::duration_ms),
            staged
                .width
                .zip(staged.height)
                .filter(|(width, height)| *width > 0 && *height > 0)
                .map(|(width, height)| format!("{width}x{height}")),
        ]
        .into_iter()
        .flatten()
        .collect();
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .p_3()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised.opacity(0.4))
            .child(
                // `FileTypeChip`.
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(36.))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(p.accent_border)
                    .bg(p.accent_soft)
                    .text_color(p.accent)
                    .map(
                        |this| match super::file_extension_label(&staged.file_name) {
                            Some(extension) => {
                                this.child(div().fs_2xs().mono().semibold().child(extension))
                            }
                            None => this.child(icon_sized("video", 16., p.accent)),
                        },
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .fs_sm()
                            .semibold()
                            .text_color(p.foreground)
                            .child(staged.file_name.clone()),
                    )
                    .when(!details.is_empty(), |this| {
                        this.child(
                            div()
                                .truncate()
                                .fs_xs()
                                .text_color(p.foreground_muted)
                                .child(details.join(" - ")),
                        )
                    }),
            )
    }
}

impl ModalView for ImportClipDialog {
    fn request_dismiss(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        !ImportState::pending(cx)
    }
}

/// Drops a staged pick the user didn't import (`discard`).
fn discard(id: &str, cx: &mut App) {
    let discard = Desktop::invoke("recording.discardStagedLibraryImport", vec![json!(id)], cx);
    cx.spawn(async move |cx| {
        if let Err(error) = discard.await {
            cx.update(|cx| {
                toast::error(error_message(&error, "Could not clear staged import."), cx)
            });
        }
    })
    .detach();
}

fn field_label(text: SharedString, cx: &App) -> Div {
    div()
        .fs_xs()
        .semibold()
        .text_color(cx.palette().foreground_muted)
        .child(text)
}

fn field_error(text: SharedString, cx: &App) -> Div {
    div().fs_xs().text_color(cx.palette().danger).child(text)
}

impl Render for ImportClipDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = ImportState::pending(cx);
        let title_invalid = self.submitted && self.title_value(cx).is_empty();
        let game_invalid = self.submitted && self.game_value.is_none();
        dialog::panel_secondary(480., cx)
            .child(dialog::header(
                t("Import media"),
                Some(t("Add details before the file enters your library.")),
                cx,
            ))
            .child(
                dialog::body()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(self.summary(cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(field_label(t("Title"), cx))
                            .child(
                                TextField::new(&self.title)
                                    .disabled(pending)
                                    .invalid(title_invalid),
                            )
                            .when(title_invalid, |this| {
                                this.child(field_error(t("Add a title to import this clip."), cx))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(field_label(t("Game"), cx))
                            .child(self.game.clone())
                            .when(game_invalid, |this| {
                                this.child(field_error(t("Pick a game to import this clip."), cx))
                            }),
                    ),
            )
            .child(
                dialog::footer()
                    .child(
                        Button::new("import-cancel")
                            .quiet()
                            .label(t("Cancel"))
                            .disabled(pending)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    )
                    .child(
                        Button::new("import-commit")
                            .primary()
                            .map(|this| {
                                if pending {
                                    this.loading(true).label(t("Importing..."))
                                } else {
                                    this.icon("upload").label(t("Import clip"))
                                }
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
