//! The local capture editor (`/library/$captureId`: `LibraryEditorContent`,
//! `LocalEditorBody`, `library-capture-publish.ts`): the capture fills the
//! stage with a single-range trimmer under it (or the screenshot editor for
//! a screenshot), and the metadata sheet sits on the right with the post,
//! save, and delete actions pinned to its bottom.

use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use alloy_host::capture_library::LibraryExport;
use alloy_host::runtime::DesktopRuntime;
use anyhow::{Context as _, Result, anyhow, bail};
use futures::StreamExt as _;
use gpui_kit::*;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt as _;

use super::shared::{
    ActionFeedback, Baseline, DraftState, HandoffPoster, Location, LocationDelete, Shortcut,
    SplitButton, clear_handoff_poster, clip_link, editor_layout, editor_message, entry_route,
    error_message, feedback_face, file_location, footer, handoff_poster, install_leave_guard,
    leave_to, nav_button, poster_fill, run_feedback, sheet, shortcut, users_from_capture_mentions,
};
use crate::api::{GameRef, Privacy, UploadLimits};
use crate::app::AppState;
use crate::components::clip_card::loading_state;
use crate::components::metadata::{
    CLIP_DESCRIPTION_MAX, ClipMetadataDraft, ClipMetadataEditor, MetadataOptions, format_tags,
    parse_tag_string,
};
use crate::components::screenshot_editor::{ScreenshotEditor, upload_limits};
use crate::components::trim::{
    MIN_TRIM_MS, TrimPlayback, TrimRange, VolumeControl, media_aspect_ratio, media_stage,
    transport_controls, trim_bar,
};
use crate::components::waveform::{WaveformSource, waveform};
use crate::desktop::Desktop;
use crate::format;
use crate::i18n::{t, tf};
use crate::pages::library::actions::{self, DeleteDialog};
use crate::pages::library::data::{
    CaptureKind, Current, ItemView, LibraryEntry, LibraryItem, LibraryStore, Navigation,
};
use crate::player::{PlayerEvent, PlayerOptions, PlayerSource, VideoPlayer};
use crate::router::Route;
use crate::runtime;
use crate::shell;
use crate::ui::Button;
use crate::ui::dialog;
use crate::ui::menu::{MenuEntry, Popup};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::upload::queue::{QueueKind, UploadQueue};
use crate::upload::{self, PublishJob, PublishPayload};

/// What a save last wrote, standing in for the item until the snapshot
/// refresh lands with it, so the draft doesn't flash dirty
/// (`SavedValue<T>`): valid while the item still holds `over`.
struct Saved<T> {
    over: T,
    value: T,
}

/// The editor for one capture (`EditorBody`, keyed by the item's id).
struct Body {
    view: ItemView,
    image: bool,
    playback: Entity<TrimPlayback>,
    player: Option<Entity<VideoPlayer>>,
    metadata: Entity<ClipMetadataEditor>,
    screenshot: Option<Entity<ScreenshotEditor>>,
    /// The game the draft follows until the user picks another.
    initial_game: Option<GameRef>,
    saved_metadata: Option<Saved<Baseline>>,
    saved_trim: Option<Saved<Option<(u64, u64)>>>,
    handoff: Option<HandoffPoster>,
    frame_ready: bool,
    /// What the metadata form was last told, so render only tells it again
    /// when it changes.
    form_state: (bool, bool),
    _subscriptions: Vec<Subscription>,
}

impl Body {
    /// `savedLocalMetadata`, or what the last save wrote.
    fn saved_metadata(&self) -> Baseline {
        let current = saved_local_metadata(&self.view);
        match &self.saved_metadata {
            Some(saved) if saved.over == current => saved.value.clone(),
            _ => current,
        }
    }

    fn saved_trim(&self) -> Option<(u64, u64)> {
        let current = persisted_trim(&self.view.item);
        match &self.saved_trim {
            Some(saved) if saved.over == current => saved.value,
            _ => current,
        }
    }

    fn draft(&self, cx: &App) -> DraftState {
        DraftState::new(self.metadata.read(cx).draft(), &self.saved_metadata())
    }

    /// Whether the trim differs from the saved one; the full range saves as
    /// no trim.
    fn trim_dirty(&self, cx: &App) -> bool {
        let playback = self.playback.read(cx);
        playback.duration_ms() > 0. && playback.persisted() != self.saved_trim()
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.draft(cx).dirty() || self.trim_dirty(cx)
    }
}

pub struct CaptureEditor {
    id: String,
    store: Entity<LibraryStore>,
    focus: FocusHandle,
    body: Option<Body>,
    nav: Navigation,
    deleting: bool,
    redirected: bool,
    save: ActionFeedback,
    publish: ActionFeedback,
    location_menu: Popup,
    post_menu: Popup,
    _subscriptions: [Subscription; 2],
}

impl CaptureEditor {
    pub fn new(id: String, cx: &mut Context<Self>) -> Self {
        let store = LibraryStore::global(cx);
        let queue = UploadQueue::global(cx);
        install_leave_guard(cx.weak_entity(), Self::unsaved, cx);
        Self {
            id,
            _subscriptions: [
                cx.observe(&store, |_, _, cx| cx.notify()),
                cx.observe(&queue, |_, _, cx| cx.notify()),
            ],
            store,
            focus: cx.focus_handle(),
            body: None,
            nav: Navigation::default(),
            deleting: false,
            redirected: false,
            save: ActionFeedback::default(),
            publish: ActionFeedback::default(),
            location_menu: Popup::default(),
            post_menu: Popup::default(),
        }
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.body.as_ref().is_some_and(|body| body.unsaved(cx))
    }

    /// Keeps the body on the current item: a new one for a new id, and the
    /// fresh item otherwise.
    fn sync_body(&mut self, view: ItemView, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.body {
            Some(body) if body.view.item.id == view.item.id => {
                // A game the user hasn't picked keeps following the item, so
                // a lookup that resolves mid-edit still lands.
                if body.initial_game.as_ref().map(|game| &game.id)
                    != view.display_game.as_ref().map(|game| &game.id)
                {
                    let draft = body.metadata.read(cx).draft().clone();
                    if draft.game.as_ref().map(|game| &game.id)
                        == body.initial_game.as_ref().map(|game| &game.id)
                    {
                        let game = view.display_game.clone();
                        body.metadata.update(cx, |editor, cx| {
                            editor.set_draft(ClipMetadataDraft { game, ..draft }, window, cx)
                        });
                    }
                    body.initial_game = view.display_game.clone();
                }
                body.view = view;
            }
            _ => self.body = Some(self.build_body(view, window, cx)),
        }
    }

    fn build_body(&mut self, view: ItemView, window: &mut Window, cx: &mut Context<Self>) -> Body {
        let item = &view.item;
        let image = item.kind == CaptureKind::Screenshot;
        let duration = item.duration_ms.unwrap_or(0) as f64;
        let initial_trim = persisted_trim(item).map(|(start, end)| TrimRange {
            start_ms: start as f64,
            end_ms: end as f64,
        });
        let playback = cx.new(|cx| TrimPlayback::new(duration, initial_trim, true, cx));
        let mut subscriptions = vec![cx.observe(&playback, |_, _, cx| cx.notify())];
        let player = (!image).then(|| {
            let options = PlayerOptions {
                poster: item.thumbnail_url.clone(),
                poster_blurhash: item.thumb_blur_hash.clone(),
                duration_hint: item.duration_ms.map(|ms| ms as f64 / 1000.),
                ..PlayerOptions::default()
            };
            let source = PlayerSource::url(item.media_url.clone());
            cx.new(|cx| VideoPlayer::new(source, options, window, cx))
        });
        if let Some(player) = &player {
            playback.update(cx, |playback, cx| playback.attach(player, cx));
            subscriptions.push(cx.subscribe(player, |this, _, event: &PlayerEvent, cx| {
                if *event == PlayerEvent::FrameReady
                    && let Some(body) = &mut this.body
                    && !body.frame_ready
                {
                    body.frame_ready = true;
                    clear_handoff_poster(&body.view.item.id, cx);
                    cx.notify();
                }
            }));
        }
        let screenshot = image.then(|| {
            let url = item.media_url.clone();
            cx.new(|cx| ScreenshotEditor::new(fetch_bytes(url), false, cx))
        });
        if let Some(screenshot) = &screenshot {
            subscriptions.push(cx.observe(screenshot, |_, _, cx| cx.notify()));
        }
        let draft = ClipMetadataDraft {
            title: item.title.clone(),
            description: item.description.clone().unwrap_or_default(),
            game: view.display_game.clone(),
            mentions: users_from_capture_mentions(item),
            tags: parse_tag_string(item.tags.as_deref().unwrap_or("")),
        };
        let options = MetadataOptions {
            show_tags: true,
            disabled: false,
            focus_game: false,
        };
        let metadata = cx.new(|cx| ClipMetadataEditor::new(draft, options, window, cx));
        subscriptions.push(cx.observe(&metadata, |_, _, cx| cx.notify()));
        let handoff = handoff_poster(&item.id, cx);
        Body {
            image,
            playback,
            player,
            metadata,
            screenshot,
            initial_game: view.display_game.clone(),
            saved_metadata: None,
            saved_trim: None,
            frame_ready: handoff.is_none(),
            handoff,
            form_state: (false, false),
            view,
            _subscriptions: subscriptions,
        }
    }

    fn can_publish(&self, body: &Body, draft: &DraftState, locked: bool, cx: &App) -> bool {
        !self.save.pending()
            && !self.publish.pending()
            && !self.deleting
            && !locked
            && !draft.title_invalid
            && (body.image || body.playback.read(cx).range_ms() >= MIN_TRIM_MS)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = &self.body else { return };
        let draft = body.draft(cx);
        let trim_dirty = body.trim_dirty(cx);
        if self.save.pending() || self.publish.pending() || self.deleting || draft.title_invalid {
            return;
        }
        if !draft.dirty() && !trim_dirty {
            return;
        }
        let item = body.view.item.clone();
        let values = body.metadata.read(cx).draft().clone();
        let current_trim = body.playback.read(cx).persisted();
        let trim_over = persisted_trim(&item);
        let metadata_over = saved_local_metadata(&body.view);
        let dirty = draft.dirty();
        let mut patch = serde_json::Map::new();
        patch.insert("id".into(), json!(item.id));
        if draft.title_changed {
            patch.insert("title".into(), json!(draft.title));
        }
        if draft.description_changed {
            patch.insert(
                "description".into(),
                json!(Some(&draft.description).filter(|text| !text.is_empty())),
            );
        }
        if draft.tags_changed {
            let tags = format_tags(&values.tags);
            patch.insert(
                "tags".into(),
                json!(Some(tags).filter(|tags| !tags.is_empty())),
            );
        }
        if draft.mentions_changed {
            let mentions: Vec<Value> = values
                .mentions
                .iter()
                .map(
                    |user| json!({ "id": user.id, "username": user.username, "image": user.image }),
                )
                .collect();
            patch.insert("mentions".into(), Value::Array(mentions));
        }
        if draft.game_changed {
            let game = values.game.as_ref();
            patch.insert("gameName".into(), json!(game.map(|game| &game.name)));
            patch.insert(
                "gameIconUrl".into(),
                json!(game.and_then(|game| game.icon_url.as_ref().or(game.logo_url.as_ref()))),
            );
        }
        let baseline = Baseline {
            title: draft.title.clone(),
            description: draft.description.clone(),
            game_id: values.game.as_ref().map(|game| game.id.clone()),
            mention_ids: draft.mention_ids.clone(),
            tags: values.tags.clone(),
        };
        let fail = |error: anyhow::Error| error_message(&error, t("Couldn't save changes"));
        let task = cx.spawn_in(window, async move |this, cx| {
            // Trim saves first: a metadata save may move the capture's file,
            // retiring the id the trim call looks up.
            if trim_dirty {
                let (start, end) = match current_trim {
                    Some((start, end)) => (json!(start), json!(end)),
                    None => (Value::Null, Value::Null),
                };
                let payload = json!({ "id": item.id, "trimStartMs": start, "trimEndMs": end });
                bridge("recording.setLibraryCaptureTrim", payload, cx)
                    .await
                    .map_err(fail)?;
                this.update(cx, |this, _| {
                    if let Some(body) = &mut this.body {
                        body.saved_trim = Some(Saved {
                            over: trim_over,
                            value: current_trim,
                        });
                    }
                })
                .ok();
            }
            let result = if dirty {
                let value = bridge("recording.updateLibraryCapture", Value::Object(patch), cx)
                    .await
                    .map_err(fail)?;
                Some(value["id"].as_str().unwrap_or(&item.id).to_owned())
            } else {
                None
            };
            if result.is_some() {
                let (title, description) = (baseline.title.clone(), baseline.description.clone());
                this.update_in(cx, |this, window, cx| {
                    if let Some(body) = &mut this.body {
                        body.metadata.update(cx, |editor, cx| {
                            let draft = ClipMetadataDraft {
                                title,
                                description,
                                ..editor.draft().clone()
                            };
                            editor.set_draft(draft, window, cx);
                        });
                        body.saved_metadata = Some(Saved {
                            over: metadata_over,
                            value: baseline,
                        });
                    }
                })
                .ok();
            }
            this.update(cx, |this, cx| {
                this.store.update(cx, |store, cx| store.refresh(cx))
            })
            .ok();
            if let Some(id) = result.filter(|id| *id != item.id) {
                cx.update(|window, cx| leave_to(Route::LibraryCapture { id }, true, window, cx))
                    .ok();
            }
            Ok(true)
        });
        run_feedback(self, |this| &mut this.save, task, cx);
    }

    fn publish(&mut self, privacy: Privacy, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = &self.body else { return };
        if publish_locked(&body.view.item, cx) {
            return;
        }
        let draft = body.draft(cx);
        if draft.title.is_empty() {
            return;
        }
        let Some(runtime) = Desktop::runtime(cx) else {
            return;
        };
        let values = body.metadata.read(cx).draft().clone();
        let item = body.view.item.clone();
        let trim = body.playback.read(cx).trim();
        let screenshot = body
            .screenshot
            .as_ref()
            .filter(|editor| !editor.read(cx).edit().is_default())
            .map(|editor| editor.update(cx, |editor, cx| editor.export(cx)));
        let input = PublishInput {
            runtime,
            cache: AppState::get(cx).paths.cache.clone(),
            title: draft.title.clone(),
            description: Some(draft.description.clone()).filter(|text| !text.is_empty()),
            game_id: values.game.as_ref().map(|game| game.id.clone()),
            game_slug: values.game.as_ref().map(|game| game.slug.clone()),
            privacy,
            mention_ids: draft.mention_ids.clone(),
            tags: values.tags.clone(),
            limits: upload_limits(cx),
            trim,
            item,
        };
        let origin = AppState::api(cx).map(|api| api.origin().clone());
        let task = cx.spawn_in(window, async move |_, cx| {
            if input
                .description
                .as_ref()
                .is_some_and(|text| text.chars().count() > CLIP_DESCRIPTION_MAX)
            {
                return Err(tf(
                    "Description can be at most {max} characters",
                    &[("max", &CLIP_DESCRIPTION_MAX)],
                )
                .to_string());
            }
            let fail = |error: anyhow::Error| error_message(&error, t("Couldn't prepare clip"));
            let edited = match screenshot {
                Some(export) => Some(export.await.map_err(fail)?),
                None => None,
            };
            let slug = input.game_slug.clone();
            let job = input.job(edited);
            let publish = cx.update(|_, cx| upload::publish(job, cx)).map_err(fail)?;
            let Some(clip_id) = publish.await.map_err(fail)? else {
                return Ok(true);
            };
            if privacy == Privacy::Unlisted
                && let Some(origin) = &origin
            {
                let link = clip_link(origin, slug.as_deref(), &clip_id);
                cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(link)))
                    .ok();
            }
            // The overflow menu can publish a dirty draft, which the upload
            // takes along, so leaving doesn't ask.
            cx.update(|window, cx| leave_to(Route::Library, true, window, cx))
                .ok();
            Ok(true)
        });
        run_feedback(self, |this| &mut this.publish, task, cx);
    }

    /// "Delete this capture?", then on to the next entry (`deleteCapture`).
    fn request_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = &self.body else { return };
        let id = body.view.item.id.clone();
        let fallback = self
            .nav
            .next
            .as_ref()
            .or(self.nav.prev.as_ref())
            .map(entry_route)
            .unwrap_or(Route::Library);
        let editor = cx.weak_entity();
        DeleteDialog::open(
            t("Delete this capture?"),
            t("The file will be moved to your system trash."),
            t("Delete capture"),
            t("Deleting..."),
            None,
            move |_, window, cx| {
                let set_deleting = |editor: &WeakEntity<Self>, deleting: bool, cx: &mut App| {
                    editor
                        .update(cx, |this, cx| {
                            this.deleting = deleting;
                            cx.notify();
                        })
                        .ok();
                };
                set_deleting(&editor, true, cx);
                let delete = actions::delete_local_copy(id.clone(), cx);
                let editor = editor.clone();
                let fallback = fallback.clone();
                window.spawn(cx, async move |cx| {
                    let result = delete.await;
                    cx.update(|_, cx| set_deleting(&editor, false, cx)).ok();
                    match result {
                        Ok(()) => {
                            cx.update(|window, cx| leave_to(fallback, true, window, cx))
                                .ok();
                            Ok(())
                        }
                        Err(error) => Err(error_message(&error, t("Couldn't delete capture"))),
                    }
                })
            },
            window,
            cx,
        );
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = &self.body else { return };
        let screenshot_focused = body
            .screenshot
            .as_ref()
            .is_some_and(|editor| editor.read(cx).focus_handle().is_focused(window));
        if (!self.focus.is_focused(window) && !screenshot_focused) || dialog::any_open(cx) {
            return;
        }
        match shortcut(event, body.unsaved(cx)) {
            Some(Shortcut::TogglePlayback) => {
                body.playback
                    .update(cx, |playback, cx| playback.toggle_playback(cx));
            }
            Some(Shortcut::Previous) => match &self.nav.prev {
                Some(entry) => shell::redirect(entry_route(entry), window, cx),
                None => return,
            },
            Some(Shortcut::Next) => match &self.nav.next {
                Some(entry) => shell::redirect(entry_route(entry), window, cx),
                None => return,
            },
            Some(Shortcut::Delete) => self.request_delete(window, cx),
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_stage(&self, body: &Body, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(screenshot) = &body.screenshot {
            return vec![screenshot.clone().into_any_element()];
        }
        let Some(player) = &body.player else {
            return Vec::new();
        };
        let item = &body.view.item;
        let mut overlays = vec![player.clone().into_any_element()];
        overlays.extend(nav_button(true, self.nav.prev.as_ref()));
        overlays.extend(nav_button(false, self.nav.next.as_ref()));
        if let Some(poster) = body.handoff.as_ref().filter(|_| !body.frame_ready) {
            overlays.push(poster_fill(poster, cx).bg(black()).into_any_element());
        }
        let waveform = waveform(
            WaveformSource::File(PathBuf::from(&item.filename)),
            format!(
                "desktop:{}:{}:{}",
                item.id, item.modified_at, item.size_bytes
            ),
            None,
            cx,
        );
        vec![
            media_stage(media_aspect_ratio(item.width, item.height), overlays).into_any_element(),
            transport_controls(
                &body.playback,
                vec![VolumeControl::new(player.clone()).into_any_element()],
                cx,
            )
            .into_any_element(),
            trim_bar(&body.playback, &waveform, cx).into_any_element(),
        ]
    }

    fn render_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(body) = &mut self.body else {
            return Empty.into_any_element();
        };
        let draft = body.draft(cx);
        let trim_dirty = body.trim_dirty(cx);
        let saving = self.save.pending();
        let publishing = self.publish.pending();
        let deleting = self.deleting;
        let locked = publish_locked(&body.view.item, cx);
        let form_state = (saving || publishing || deleting, draft.title_invalid);
        if body.form_state != form_state {
            body.form_state = form_state;
            body.metadata.update(cx, |editor, cx| {
                editor.set_disabled(form_state.0, cx);
                editor.set_invalid(form_state.1, false, cx);
            });
        }
        if let Some(screenshot) = &body.screenshot {
            screenshot.update(cx, |editor, cx| {
                editor.set_disabled(saving || publishing || deleting, cx)
            });
        }
        let body = self.body.as_ref().expect("the body was just checked");
        let can_publish = self.can_publish(body, &draft, locked, cx);
        let item = body.view.item.clone();
        let metadata = body.metadata.clone();

        let primary_publishes = !draft.dirty() && !trim_dirty;
        let primary_disabled = if primary_publishes {
            !can_publish
        } else {
            saving || publishing || deleting || draft.title_invalid
        };
        let label = if primary_publishes {
            if locked {
                t("Uploading…")
            } else if publishing {
                t("Preparing...")
            } else {
                t("Post")
            }
        } else if saving {
            t("Saving...")
        } else {
            t("Save")
        };
        let state = if primary_publishes {
            &self.publish.state
        } else {
            &self.save.state
        };
        let (primary_icon, primary_label) = feedback_face(
            state,
            if primary_publishes { "upload" } else { "save" },
            label.clone(),
            label,
            if primary_publishes {
                t("Started")
            } else {
                t("Saved")
            },
        );
        let editor = cx.weak_entity();
        let mut entries = Vec::new();
        if !primary_publishes {
            let editor = editor.clone();
            entries.push(
                MenuEntry::item("capture-post", t("Post"), move |window, cx| {
                    editor
                        .update(cx, |this, cx| this.publish(Privacy::Public, window, cx))
                        .ok();
                })
                .icon("upload")
                .disabled(!can_publish),
            );
        }
        entries.push({
            let editor = editor.clone();
            MenuEntry::item("capture-link", t("Create Link"), move |window, cx| {
                editor
                    .update(cx, |this, cx| this.publish(Privacy::Unlisted, window, cx))
                    .ok();
            })
            .icon("link-2")
            .disabled(!can_publish)
        });

        let location = Location {
            label: t("On Device"),
            icon: "monitor",
            size_bytes: Some(item.size_bytes),
            local: Some(item),
            allow_remove_local: false,
            download: None,
            delete: Some(LocationDelete {
                disabled: deleting,
                label: t("Delete capture"),
                pending: deleting,
                pending_label: t("Deleting..."),
                on_select: Rc::new({
                    let editor = editor.clone();
                    move |window, cx| {
                        editor
                            .update(cx, |this, cx| this.request_delete(window, cx))
                            .ok();
                    }
                }),
            }),
        };
        sheet(cx)
            .id("capture-sheet")
            .overflow_y_scroll()
            .smooth_scroll(None)
            .p_4()
            .gap_5()
            .child(metadata)
            .child(file_location(
                location,
                self.location_menu.is_open(),
                {
                    let editor = editor.clone();
                    move |_, cx| {
                        editor
                            .update(cx, |this, cx| {
                                this.location_menu.toggle();
                                cx.notify();
                            })
                            .ok();
                    }
                },
                {
                    let editor = editor.clone();
                    move |_, cx| {
                        editor
                            .update(cx, |this, cx| {
                                this.location_menu.dismiss();
                                cx.notify();
                            })
                            .ok();
                    }
                },
                cx,
            ))
            .child(
                footer(cx)
                    .child(
                        Button::new("capture-cancel")
                            .ghost()
                            .label(t("Cancel"))
                            .disabled(deleting || publishing || saving)
                            .on_click(|_, window, cx| leave_to(Route::Library, false, window, cx)),
                    )
                    .child(SplitButton {
                        id: "capture-primary",
                        icon: primary_icon,
                        label: primary_label,
                        disabled: primary_disabled,
                        on_click: Rc::new({
                            let editor = editor.clone();
                            move |window, cx| {
                                editor
                                    .update(cx, |this, cx| {
                                        if primary_publishes {
                                            this.publish(Privacy::Public, window, cx)
                                        } else {
                                            this.save(window, cx)
                                        }
                                    })
                                    .ok();
                            }
                        }),
                        menu_disabled: publishing || deleting || saving,
                        menu_open: self.post_menu.is_open(),
                        on_toggle: Rc::new({
                            let editor = editor.clone();
                            move |_, cx| {
                                editor
                                    .update(cx, |this, cx| {
                                        this.post_menu.toggle();
                                        cx.notify();
                                    })
                                    .ok();
                            }
                        }),
                        on_dismiss: Rc::new(move |_, cx| {
                            editor
                                .update(cx, |this, cx| {
                                    this.post_menu.dismiss();
                                    cx.notify();
                                })
                                .ok();
                        }),
                        entries,
                    }),
            )
            .into_any_element()
    }
}

impl Render for CaptureEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = Current::Local(self.id.clone());
        let nav = self
            .store
            .update(cx, |store, cx| store.navigation(&current, cx));
        let store = self.store.read(cx);
        let (ready, error, refreshing) = (
            store.snapshot().is_some(),
            store.error().map(str::to_owned),
            store.refreshing(),
        );
        let root = div()
            .id("capture-editor")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(Self::key_down))
            .capture_any_mouse_down(
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            );
        if let Some(error) = error {
            return root.child(editor_message(
                "folder-x",
                t("Couldn't scan the library"),
                Some(error.into()),
                cx,
            ));
        }
        if !ready {
            return root.child(loading_state(cx));
        }
        let view = match &nav.current {
            Some(LibraryEntry::Cloud { row, .. }) => {
                // The capture was uploaded: its clip's editor takes over.
                if !self.redirected {
                    self.redirected = true;
                    let route = Route::LibraryClip { id: row.id.clone() };
                    window.defer(cx, move |window, cx| shell::redirect(route, window, cx));
                }
                return root.child(loading_state(cx));
            }
            Some(LibraryEntry::Local { item }) => item.clone(),
            None if refreshing => return root.child(loading_state(cx)),
            None => {
                return root.child(editor_message(
                    "file-question-mark",
                    t("Capture not found"),
                    Some(t(
                        "It may have been moved or deleted from the capture folder.",
                    )),
                    cx,
                ));
            }
        };
        self.nav = nav;
        self.sync_body(view, window, cx);
        let stage = match &self.body {
            Some(body) => self.render_stage(body, cx),
            None => Vec::new(),
        };
        let sheet = self.render_sheet(cx);
        root.child(editor_layout(stage, sheet))
    }
}

/// Whether the capture is published already or on its way up
/// (`publishLocked`).
fn publish_locked(item: &LibraryItem, cx: &mut App) -> bool {
    item.uploaded_clip_id.is_some()
        || upload::queue_items(cx).iter().any(|entry| {
            entry.kind == QueueKind::Upload
                && entry.local_capture_id.as_deref() == Some(item.id.as_str())
        })
}

/// The persisted trim, or None for an untrimmed capture (`persistedTrim`).
fn persisted_trim(item: &LibraryItem) -> Option<(u64, u64)> {
    item.trim_start_ms.zip(item.trim_end_ms)
}

/// What the capture has saved (`savedLocalMetadata`).
fn saved_local_metadata(view: &ItemView) -> Baseline {
    let item = &view.item;
    Baseline {
        title: item.title.trim().to_owned(),
        description: item.description.as_deref().unwrap_or("").trim().to_owned(),
        game_id: view.display_game.as_ref().map(|game| game.id.clone()),
        mention_ids: item
            .mentions
            .iter()
            .map(|mention| mention.id.clone())
            .collect(),
        tags: parse_tag_string(item.tags.as_deref().unwrap_or("")),
    }
}

/// Runs a `recording.*` operation from an editor task.
async fn bridge(
    operation: &'static str,
    payload: Value,
    cx: &mut AsyncWindowContext,
) -> Result<Value> {
    cx.update(|_, cx| Desktop::invoke(operation, vec![payload], cx))?
        .await
}

/// Reads a capture from the runtime's loopback media server.
fn fetch_bytes(url: String) -> impl Future<Output = Result<Vec<u8>>> + 'static {
    runtime::io(async move {
        let url = loopback(&url)?;
        let response = reqwest::get(url).await?.error_for_status()?;
        Ok(response.bytes().await?.to_vec())
    })
}

/// Media URLs from the runtime must point at its loopback server.
fn loopback(url: &str) -> Result<url::Url> {
    let url = url::Url::parse(url)?;
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(domain)) => domain == "localhost",
        None => false,
    };
    if url.scheme() != "http" || !local {
        bail!("the capture media URL is not local");
    }
    Ok(url)
}

/// What a capture publish needs once it leaves the editor
/// (`CapturePublishInput`).
struct PublishInput {
    runtime: Arc<DesktopRuntime>,
    cache: PathBuf,
    item: LibraryItem,
    trim: TrimRange,
    /// Already normalized and non-empty.
    title: String,
    description: Option<String>,
    game_id: Option<String>,
    game_slug: Option<String>,
    privacy: Privacy,
    mention_ids: Vec<String>,
    tags: Vec<String>,
    limits: Option<UploadLimits>,
}

impl PublishInput {
    /// Enqueues the capture (`exportAndPublishCapture`): the upload queue
    /// runs the slow export so the editor can return to the library at once.
    /// `edited` is a screenshot's edited PNG.
    fn job(self, edited: Option<Vec<u8>>) -> PublishJob {
        PublishJob::Deferred {
            title: self.title.clone(),
            size_bytes: estimated_size(&self.item, self.trim),
            thumb_url: self.item.thumbnail_url.clone(),
            thumb_blurhash: self.item.thumb_blur_hash.clone(),
            local_capture_id: Some(self.item.id.clone()),
            prepare: Box::new(move || Box::pin(self.prepare(edited))),
        }
    }

    /// `prepareCapturePublishPayload`.
    async fn prepare(self, edited: Option<Vec<u8>>) -> Result<PublishPayload> {
        if self.item.kind == CaptureKind::Screenshot {
            return self.prepare_screenshot(edited).await;
        }
        // The host stream-copies the selection from the keyframe before it
        // and reports the selection as a trim, so the server's cut is the
        // only encode.
        let request = json!({
            "id": self.item.id,
            "segments": [{
                "startMs": self.trim.start_ms.round() as u64,
                "endMs": self.trim.end_ms.round() as u64,
            }],
            "allowServerTrim": true,
        });
        let exported = self
            .runtime
            .invoke("recording.exportLibraryCapture", &[request])
            .await
            .map_err(|error| anyhow!(error))?;
        let exported: LibraryExport = serde_json::from_value(exported)?;
        let path = self
            .cache
            .join(format!("publish-{}.mp4", uuid::Uuid::new_v4()));
        let partial = PartialFile(Some(path.clone()));
        let downloaded = download(&exported.media_url, &path).await;
        // The file holds the bytes from here on; the host may delete its
        // render now.
        if let Err(error) = self
            .runtime
            .invoke("recording.releaseLibraryExport", &[json!(exported.id)])
            .await
        {
            log::debug!("Could not release the capture export: {error}");
        }
        let size_bytes = downloaded.context("Could not read exported clip.")?;
        if exported.content_type != "video/mp4" {
            bail!("Exported clip type is not supported for upload.");
        }
        let trim = exported.trim_start_ms.zip(exported.trim_end_ms);
        Ok(PublishPayload {
            file: partial.keep(),
            content_type: exported.content_type,
            title: self.title,
            description: self.description,
            game_id: self.game_id,
            privacy: self.privacy,
            width: exported.width.or(self.item.width).unwrap_or(0),
            height: exported.height.or(self.item.height).unwrap_or(0),
            duration_ms: exported.duration_ms,
            size_bytes,
            trim,
            mentioned_user_ids: self.mention_ids,
            tags: self.tags,
            local_capture_id: Some(self.item.id),
            // The upload is this range of the capture, trimmed or not.
            local_clip_source: Some((
                exported.source_start_ms,
                exported
                    .source_end_ms
                    .saturating_sub(exported.source_start_ms),
            )),
        })
    }

    async fn prepare_screenshot(self, edited: Option<Vec<u8>>) -> Result<PublishPayload> {
        let (bytes, content_type, extension) = match edited {
            Some(png) => (png, "image/png", "png"),
            None => {
                let url = loopback(&self.item.media_url)?;
                let response = reqwest::get(url)
                    .await
                    .and_then(|response| response.error_for_status())
                    .map_err(|_| anyhow!(t("Could not read screenshot.")))?;
                let bytes = response.bytes().await?.to_vec();
                let (content_type, extension) = screenshot_type(&self.item.file_name)?;
                (bytes, content_type, extension)
            }
        };
        // `probeImage`: the server's limits, checked before the upload.
        if let Some(limits) = &self.limits
            && bytes.len() as u64 > limits.screenshot_max_bytes
        {
            bail!(tf(
                "Screenshot exceeds {limit}",
                &[("limit", &format::bytes(limits.screenshot_max_bytes))]
            ));
        }
        let (width, height) = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()?
            .into_dimensions()?;
        if let Some(limits) = &self.limits
            && u64::from(width) * u64::from(height) > limits.screenshot_max_pixels
        {
            bail!(t("Image dimensions are too large"));
        }
        let path = self
            .cache
            .join(format!("publish-{}.{extension}", uuid::Uuid::new_v4()));
        let partial = PartialFile(Some(path.clone()));
        tokio::fs::write(&path, &bytes).await?;
        Ok(PublishPayload {
            file: partial.keep(),
            content_type: content_type.into(),
            title: self.title,
            description: self.description,
            game_id: self.game_id,
            privacy: self.privacy,
            width,
            height,
            duration_ms: 0,
            size_bytes: bytes.len() as u64,
            trim: None,
            mentioned_user_ids: self.mention_ids,
            tags: self.tags,
            local_capture_id: Some(self.item.id),
            local_clip_source: None,
        })
    }
}

/// `contentTypeForFile` for the still formats the server takes.
fn screenshot_type(file_name: &str) -> Result<(&'static str, &'static str)> {
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => Ok(("image/png", "png")),
        "jpg" | "jpeg" => Ok(("image/jpeg", "jpg")),
        "webp" => Ok(("image/webp", "webp")),
        _ => bail!("Unsupported screenshot type."),
    }
}

/// Streams the export from the runtime's loopback server into `path`,
/// returning its size.
async fn download(url: &str, path: &std::path::Path) -> Result<u64> {
    let url = loopback(url)?;
    let response = reqwest::get(url).await?.error_for_status()?;
    let mut file = tokio::fs::File::create(path).await?;
    let mut stream = response.bytes_stream();
    let mut size = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        size += chunk.len() as u64;
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(size)
}

/// The export's size, guessed from the kept share of the capture
/// (`estimatedExportSizeBytes`).
fn estimated_size(item: &LibraryItem, trim: TrimRange) -> u64 {
    match item.duration_ms.filter(|duration| *duration > 0) {
        Some(duration) => {
            let ratio = ((trim.end_ms - trim.start_ms).max(0.) / duration as f64).min(1.);
            ((item.size_bytes as f64 * ratio).round() as u64).max(1)
        }
        None => item.size_bytes,
    }
}

/// A file the prepare step is writing. It is deleted if the step fails or
/// is cancelled (its future dropped) before handing the file to the queue.
struct PartialFile(Option<PathBuf>);

impl PartialFile {
    fn keep(mut self) -> PathBuf {
        self.0.take().unwrap_or_default()
    }
}

impl Drop for PartialFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
