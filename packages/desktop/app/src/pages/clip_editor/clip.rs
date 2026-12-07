//! The uploaded clip editor (`/library/clips/$clipId`:
//! `LibraryClipEditorPage`, `ClipEditorBody`, `useClipEditorMedia`,
//! `ClipEditorStage`, `ClipEditorDetails`, `ClipProcessingNotice`,
//! `SetPosterButton`, `useServerBackedClipDelete`): the local capture
//! editor's stage and trimmer on the left, and the clip's details on the
//! right. Saving a trim cuts the clip's media on the server and reprocesses
//! it in place.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use alloy_host::capture_library::{DownloadState, DownloadStatus};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::shared::{
    ActionFeedback, Baseline, DraftState, Feedback, HandoffPoster, Location, LocationDelete,
    Shortcut, SplitButton, clip_link, editor_layout, editor_message, entry_route, error_message,
    feedback_face, file_location, footer, install_leave_guard, leave_to, nav_button, poster_fill,
    run_feedback, set_handoff_poster, sheet, shortcut,
};
use crate::api::{Clip, ClipStatus, MediaKind, Privacy, Role, ThumbWidth};
use crate::app::AppState;
use crate::components::clip_card::loading_state;
use crate::components::metadata::{ClipMetadataDraft, ClipMetadataEditor, MetadataOptions};
use crate::components::screenshot_editor::ScreenshotEditor;
use crate::components::trim::{
    MIN_TRIM_MS, TrimPlayback, TrimRange, VolumeControl, media_aspect_ratio, media_stage,
    transport_controls, trim_bar,
};
use crate::components::waveform::{Waveform, WaveformSource, WaveformStatus, waveform};
use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::pages::invalidate_clips;
use crate::pages::library::actions::{self, DeleteDialog};
use crate::pages::library::data::{
    Current, LibraryStore, Navigation, local_clip_source, versioned_media_url,
};
use crate::player::{PlayerOptions, PlayerSource, VideoPlayer};
use crate::router::Route;
use crate::runtime;
use crate::shell;
use crate::theme::ActivePalette;
use crate::ui::dialog;
use crate::ui::menu::{MenuEntry, Popup};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::toast;
use crate::ui::{Button, RADIUS_LG, TextScale, spinner};
use crate::upload;
use crate::upload::queue::{QueueKind, UploadQueue};

/// While a clip encodes, its row refreshes this often.
const POLL_INTERVAL: Duration = Duration::from_millis(2_500);

/// What the visibility controls can do (`VisibilityIntent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    Post,
    Unpost,
    CreateLink,
    DisableLink,
}

/// `VISIBILITY_ACTIONS`.
struct VisibilityAction {
    label: SharedString,
    pending_label: SharedString,
    privacy: Privacy,
    copy_link: bool,
    icon: &'static str,
    success: SharedString,
}

impl Intent {
    /// `profileVisibilityIntent`.
    fn profile(privacy: Privacy) -> Self {
        if privacy == Privacy::Public {
            Self::Unpost
        } else {
            Self::Post
        }
    }

    fn link(privacy: Privacy) -> Self {
        if privacy == Privacy::Private {
            Self::CreateLink
        } else {
            Self::DisableLink
        }
    }

    fn action(self) -> VisibilityAction {
        match self {
            Self::Post => VisibilityAction {
                label: t("Post"),
                pending_label: t("Posting..."),
                privacy: Privacy::Public,
                copy_link: true,
                icon: "globe",
                success: t("Clip posted"),
            },
            Self::Unpost => VisibilityAction {
                label: t("Unpost"),
                pending_label: t("Unposting..."),
                privacy: Privacy::Unlisted,
                copy_link: false,
                icon: "eye-off",
                success: t("Clip unposted"),
            },
            Self::CreateLink => VisibilityAction {
                label: t("Create Link"),
                pending_label: t("Creating link..."),
                privacy: Privacy::Unlisted,
                copy_link: true,
                icon: "link-2",
                success: t("Link created"),
            },
            Self::DisableLink => VisibilityAction {
                label: t("Disable Link"),
                pending_label: t("Disabling link..."),
                privacy: Privacy::Private,
                copy_link: false,
                icon: "link-2-off",
                success: t("Clip link disabled"),
            },
        }
    }
}

/// Where the stage's media comes from (`useClipEditorMedia`).
struct Media {
    source: Option<PlayerSource>,
    /// The window of a local file that maps to the clip's source, in
    /// seconds.
    range: Option<(f64, f64)>,
    duration_hint_ms: Option<u64>,
    poster: HandoffPoster,
    aspect_ratio: f32,
    waveform: Waveform,
}

/// The editor for one state of one clip (`ClipEditorBody`, keyed by the
/// clip id and whether it is processing).
struct Body {
    key: (String, bool),
    playback: Entity<TrimPlayback>,
    player: Option<Entity<VideoPlayer>>,
    metadata: Entity<ClipMetadataEditor>,
    /// The draft the row last seeded; the form follows the row while it
    /// still holds this.
    seeded: ClipMetadataDraft,
    /// A screenshot's editor, for the source version it edits.
    screenshot: Option<(Option<String>, Entity<ScreenshotEditor>)>,
    initial_trim: Option<(u64, u64)>,
    trim_pending: bool,
    image_saving: bool,
    form_state: (bool, bool),
    _subscriptions: Vec<Subscription>,
}

/// A clip download into the local library, as the runtime reports it.
#[derive(Clone)]
struct Download {
    status: DownloadStatus,
    progress: u64,
    error: Option<String>,
}

pub struct ClipEditor {
    id: String,
    store: Entity<LibraryStore>,
    focus: FocusHandle,
    row: Option<Clip>,
    failed: bool,
    body: Option<Body>,
    nav: Navigation,
    save: ActionFeedback,
    visibility: ActionFeedback,
    active_intent: Option<Intent>,
    poster: ActionFeedback,
    deleting: bool,
    location_menu: Popup,
    post_menu: Popup,
    download: Option<Download>,
    seen_library_revision: u64,
    _poll: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ClipEditor {
    pub fn new(id: String, cx: &mut Context<Self>) -> Self {
        let store = LibraryStore::global(cx);
        // The list's row shows at once while the detail loads.
        let seeded = {
            let store = store.read(cx);
            store
                .uploaded_rows(store.filters.sort)
                .iter()
                .find(|row| row.id == id)
                .cloned()
        };
        let queue = UploadQueue::global(cx);
        install_leave_guard(cx.weak_entity(), Self::unsaved, cx);
        let mut editor = Self {
            id,
            _subscriptions: vec![
                cx.observe(&store, |_, _, cx| cx.notify()),
                cx.observe(&queue, |_, _, cx| cx.notify()),
                cx.observe_global::<Desktop>(|this: &mut Self, cx| this.follow_download(cx)),
            ],
            store,
            focus: cx.focus_handle(),
            row: seeded,
            failed: false,
            body: None,
            nav: Navigation::default(),
            save: ActionFeedback::default(),
            visibility: ActionFeedback::default(),
            active_intent: None,
            poster: ActionFeedback::default(),
            deleting: false,
            location_menu: Popup::default(),
            post_menu: Popup::default(),
            download: None,
            seen_library_revision: cx.global::<Desktop>().library_revision,
            _poll: None,
        };
        editor.fetch(cx);
        editor
    }

    /// Loads the clip's row (`useClipQuery`).
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else {
            self.failed = true;
            return;
        };
        let id = self.id.clone();
        let task = runtime::io(async move { api.clip(&id).await });
        self._poll = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| match result {
                Ok(row) => this.adopt(row, cx),
                Err(error) => {
                    log::warn!("Could not load the clip: {error:#}");
                    if this.row.is_none() {
                        this.failed = true;
                    }
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Takes a row the server sent, refreshing it every few seconds while it
    /// encodes.
    fn adopt(&mut self, row: Clip, cx: &mut Context<Self>) {
        self.store
            .update(cx, |store, cx| store.patch_clip(&row, cx));
        let encoding = row.encode_active;
        self.row = Some(row);
        self._poll = encoding.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(POLL_INTERVAL).await;
                this.update(cx, |this, cx| this.fetch(cx)).ok();
            })
        });
        cx.notify();
    }

    /// Takes the row a change on the server returned, and refreshes the
    /// clip lists that show it (`invalidateClipCaches`).
    fn changed(&mut self, row: Clip, cx: &mut Context<Self>) {
        self.adopt(row, cx);
        invalidate_clips(cx);
    }

    fn unsaved(&self, cx: &App) -> bool {
        let (Some(row), Some(body)) = (&self.row, &self.body) else {
            return false;
        };
        draft_state(row, body, cx).dirty() || self.media_dirty(row, body, cx)
    }

    /// The signed-in user's rights over the clip (`useClipAccess`):
    /// whether they own it, and whether they may manage it.
    fn access(row: &Clip, cx: &App) -> (bool, bool) {
        let user = AppState::user(cx);
        let owner = user.as_ref().is_some_and(|user| user.id == row.author_id);
        let admin = user.is_some_and(|user| user.role == Role::Admin);
        (owner, owner || admin)
    }

    fn processing(row: &Clip) -> bool {
        row.status != ClipStatus::Ready || row.encode_active
    }

    fn can_trim(row: &Clip, cx: &App) -> bool {
        Self::access(row, cx).0 && !Self::processing(row) && row.media_kind != MediaKind::Image
    }

    fn trim_changed(body: &Body, cx: &App) -> bool {
        body.playback.read(cx).persisted() != body.initial_trim
    }

    fn can_save_trim(row: &Clip, body: &Body, cx: &App) -> bool {
        Self::can_trim(row, cx)
            && Self::trim_changed(body, cx)
            && body.playback.read(cx).range_ms() >= MIN_TRIM_MS
            && !body.trim_pending
    }

    fn screenshot_changed(body: &Body, cx: &App) -> bool {
        body.screenshot
            .as_ref()
            .is_some_and(|(_, editor)| !editor.read(cx).edit().is_default())
    }

    fn media_dirty(&self, row: &Clip, body: &Body, cx: &App) -> bool {
        if row.media_kind == MediaKind::Image {
            Self::screenshot_changed(body, cx)
        } else {
            Self::can_trim(row, cx) && Self::trim_changed(body, cx)
        }
    }

    fn can_save_media(row: &Clip, body: &Body, cx: &App) -> bool {
        if row.media_kind == MediaKind::Image {
            Self::screenshot_changed(body, cx)
        } else {
            Self::can_save_trim(row, body, cx)
        }
    }

    /// `useClipEditorMedia`: the linked local file while the clip is
    /// unpublished or when it holds the clip's source, else the server's.
    fn media(&self, row: &Clip, cx: &mut App) -> Media {
        let media_pending = row.status != ClipStatus::Ready;
        let local_item = self.nav.local_item.as_ref();
        let linked = self.store.read(cx).linked_items(&row.id);
        let local_source = local_clip_source(&linked, row);
        let local_media = local_source
            .as_ref()
            .map(|(item, _)| item)
            .or(local_item.filter(|_| media_pending))
            .cloned();
        let api = AppState::api(cx);
        let server = api.as_ref().filter(|_| !media_pending).map(|api| {
            let source = PlayerSource::url(api.clip_source_url(row));
            match api.cookie() {
                Some(cookie) => source.header("Cookie", cookie),
                None => source,
            }
        });
        let source = local_media
            .as_ref()
            .map(|item| PlayerSource::url(versioned_media_url(item)))
            .or(server);
        let range = local_source
            .as_ref()
            .map(|(_, window)| (window.start_ms as f64 / 1000., window.end_ms as f64 / 1000.));
        let duration_hint_ms = match &local_source {
            Some((_, window)) => row
                .source_duration_ms
                .or(Some(window.end_ms - window.start_ms)),
            None => local_media
                .as_ref()
                .and_then(|item| item.duration_ms)
                .or(row.source_duration_ms)
                .or(row.duration_ms),
        };
        let empty = Waveform {
            status: WaveformStatus::Empty,
            peaks: Default::default(),
        };
        let waveform = if row.media_kind == MediaKind::Image {
            empty
        } else if let Some(item) = &local_media {
            let path = WaveformSource::File(PathBuf::from(&item.filename));
            let key = format!("{}:{}:{}", item.id, item.modified_at, item.size_bytes);
            match &local_source {
                Some((_, window)) => waveform(
                    path,
                    format!("desktop-clip:{key}"),
                    Some((window.start_ms, window.end_ms)),
                    cx,
                ),
                None => waveform(path, format!("desktop:{key}"), None, cx),
            }
        } else if let Some(version) = row.waveform_version.clone().filter(|_| !media_pending) {
            waveform(
                WaveformSource::Server {
                    clip_id: row.id.clone(),
                    version: version.clone(),
                },
                format!("clip:{}:{version}", row.id),
                None,
                cx,
            )
        } else {
            empty
        };
        let server_poster = row
            .thumb_key
            .as_ref()
            .and(api.as_ref())
            .map(|api| api.clip_thumbnail_url(row, ThumbWidth::W1280));
        // While the server still owes a thumbnail, the upload queue may hold
        // a local poster for the pending clip.
        let queue_poster = if media_pending {
            upload::queue_items(cx)
                .into_iter()
                .find(|item| item.kind == QueueKind::Upload && item.id == row.id)
                .and_then(|item| item.thumb_url.or(item.thumb_fallback_url))
        } else {
            None
        };
        Media {
            source,
            range,
            duration_hint_ms,
            poster: HandoffPoster {
                src: server_poster
                    .or(local_item.and_then(|item| item.thumbnail_url.clone()))
                    .or(queue_poster),
                blurhash: row
                    .thumb_blur_hash
                    .clone()
                    .or(local_item.and_then(|item| item.thumb_blur_hash.clone())),
                seed: row
                    .game_id
                    .clone()
                    .or(local_item.map(|item| item.group_label.clone()))
                    .unwrap_or_else(|| row.id.clone()),
            },
            aspect_ratio: media_aspect_ratio(
                row.width.or(local_item.and_then(|item| item.width)),
                row.height.or(local_item.and_then(|item| item.height)),
            ),
            waveform,
        }
    }

    /// Keeps the body on the current clip state and its player on the
    /// current media.
    fn sync_body(
        &mut self,
        row: &Clip,
        media: &Media,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = (row.id.clone(), Self::processing(row));
        if self.body.as_ref().is_none_or(|body| body.key != key) {
            self.body = Some(build_body(row, key, window, cx));
        }
        let can_trim = Self::can_trim(row, cx);
        let Some(body) = &mut self.body else { return };
        body.playback
            .update(cx, |playback, _| playback.set_can_trim(can_trim));

        // The form follows the row while the user hasn't changed it.
        let seeded = seed_draft(row);
        if seeded != body.seeded {
            if *body.metadata.read(cx).draft() == body.seeded {
                let draft = seeded.clone();
                body.metadata
                    .update(cx, |editor, cx| editor.set_draft(draft, window, cx));
            }
            body.seeded = seeded;
        }

        // A screenshot's edit belongs to the bytes it was made on.
        if row.media_kind == MediaKind::Image && row.status == ClipStatus::Ready {
            let version = row.source_version.clone();
            if body
                .screenshot
                .as_ref()
                .is_none_or(|(edited, _)| *edited != version)
            {
                let api = AppState::api(cx);
                let (id, requested) = (row.id.clone(), version.clone());
                let load = runtime::io(async move {
                    let api = api.ok_or_else(|| anyhow::anyhow!("not signed in"))?;
                    api.clip_source(&id, requested.as_deref()).await
                });
                let editor = cx.new(|cx| ScreenshotEditor::new(load, false, cx));
                body._subscriptions
                    .push(cx.observe(&editor, |_, _, cx| cx.notify()));
                body.screenshot = Some((version, editor));
            }
            return;
        }
        body.screenshot = None;

        let options = PlayerOptions {
            range: media.range,
            poster: media.poster.src.clone(),
            poster_blurhash: media.poster.blurhash.clone(),
            duration_hint: media.duration_hint_ms.map(|ms| ms as f64 / 1000.),
            initial_time: body.playback.read(cx).current_ms() / 1000.,
            ..PlayerOptions::default()
        };
        match (&media.source, &body.player) {
            (Some(source), Some(player)) if player.read(cx).source() != source => {
                let source = source.clone();
                player.update(cx, |player, cx| player.set_source(source, options, cx));
            }
            (Some(source), None) => {
                let source = source.clone();
                let player = cx.new(|cx| VideoPlayer::new(source, options, window, cx));
                body.playback
                    .update(cx, |playback, cx| playback.attach(&player, cx));
                body.player = Some(player);
            }
            (None, Some(_)) => body.player = None,
            _ => {}
        }
    }

    /// Changes who can see the clip right away; these are publish actions,
    /// not draft fields.
    fn update_visibility(&mut self, intent: Intent, cx: &mut Context<Self>) {
        let (Some(row), Some(api)) = (&self.row, AppState::api(cx)) else {
            return;
        };
        let action = intent.action();
        if self.visibility.pending() || action.privacy == row.privacy {
            return;
        }
        self.active_intent = Some(intent);
        let id = row.id.clone();
        let privacy = action.privacy;
        let origin = api.origin().clone();
        let update =
            runtime::io(async move { api.update_clip(&id, &json!({ "privacy": privacy })).await });
        let task = cx.spawn(async move |this, cx| {
            let updated = update
                .await
                .map_err(|error| error_message(&error, t("Couldn't update visibility")))?;
            let link = clip_link(
                &origin,
                updated.game_ref.as_ref().map(|game| game.slug.as_str()),
                &updated.id,
            );
            this.update(cx, |this, cx| this.changed(updated, cx)).ok();
            if action.copy_link {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(link)));
            }
            Ok(true)
        });
        run_feedback(self, |this| &mut this.visibility, task, cx);
    }

    /// Saves everything outstanding at once: the field edits and any media
    /// edit from the stage, as two independent server calls.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(row), Some(body)) = (self.row.clone(), &self.body) else {
            return;
        };
        let draft = draft_state(&row, body, cx);
        let values = body.metadata.read(cx).draft().clone();
        let media_pending = body.trim_pending || body.image_saving;
        if self.save.pending() || media_pending || draft.title_invalid {
            return;
        }
        if Self::can_save_media(&row, body, cx) {
            self.save_media(&row, window, cx);
        }
        if !draft.dirty() {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        let mut input = serde_json::Map::new();
        if draft.title_changed {
            input.insert("title".into(), json!(draft.title));
        }
        if draft.description_changed {
            input.insert("description".into(), json!(draft.description));
        }
        if draft.game_changed {
            input.insert(
                "gameId".into(),
                json!(values.game.as_ref().map(|game| &game.id)),
            );
        }
        if draft.mentions_changed {
            input.insert("mentionedUserIds".into(), json!(draft.mention_ids));
        }
        if draft.tags_changed {
            input.insert("tags".into(), json!(values.tags));
        }
        let id = row.id.clone();
        let update = runtime::io(async move { api.update_clip(&id, &Value::Object(input)).await });
        let task = cx.spawn(async move |this, cx| {
            let updated = update
                .await
                .map_err(|error| error_message(&error, t("Couldn't save changes")))?;
            this.update(cx, |this, cx| this.changed(updated, cx)).ok();
            Ok(true)
        });
        run_feedback(self, |this| &mut this.save, task, cx);
    }

    /// The stage's pending edit: the trim (`handleSaveTrim`) or the edited
    /// screenshot (`useLibraryScreenshotEdit().save`).
    fn save_media(&mut self, row: &Clip, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let Some(body) = &mut self.body else { return };
        let id = row.id.clone();
        if row.media_kind == MediaKind::Image {
            let (Some(version), Some((_, editor))) = (row.source_version.clone(), &body.screenshot)
            else {
                return;
            };
            let export = editor.update(cx, |editor, cx| editor.export(cx));
            body.image_saving = true;
            cx.spawn_in(window, async move |this, cx| {
                let result = match export.await {
                    Ok(png) => {
                        runtime::io(async move { api.update_clip_image(&id, png, &version).await })
                            .await
                    }
                    Err(error) => Err(error),
                };
                this.update(cx, |this, cx| {
                    if let Some(body) = &mut this.body {
                        body.image_saving = false;
                    }
                    match result {
                        Ok(updated) => this.changed(updated, cx),
                        Err(error) => {
                            toast::error(error_message(&error, t("Couldn't save changes")), cx);
                            cx.notify();
                        }
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        let trim = body.playback.read(cx).trim();
        body.playback.update(cx, |playback, cx| playback.pause(cx));
        body.trim_pending = true;
        let (start, end) = (trim.start_ms.round() as u64, trim.end_ms.round() as u64);
        let request = runtime::io(async move { api.trim_clip(&id, start, end).await });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                let Some(body) = &mut this.body else { return };
                body.trim_pending = false;
                match result {
                    Ok(updated) => {
                        body.playback.update(cx, |playback, cx| {
                            playback.set_trim(TrimRange::default(), cx);
                            playback.set_current_ms(0., cx);
                        });
                        this.changed(updated, cx);
                    }
                    Err(error) => {
                        toast::error(error_message(&error, t("Couldn't trim the clip")), cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Publishes the paused frame as the poster (`SetPosterButton`); the
    /// server takes it from the stored source at the playhead.
    fn set_poster(&mut self, cx: &mut Context<Self>) {
        let (Some(row), Some(body), Some(api)) = (&self.row, &self.body, AppState::api(cx)) else {
            return;
        };
        body.playback.update(cx, |playback, cx| playback.pause(cx));
        let time_ms = body.playback.read(cx).current_ms().round().max(0.) as u64;
        let id = row.id.clone();
        let request = runtime::io(async move { api.set_clip_poster(&id, time_ms).await });
        let task = cx.spawn(async move |this, cx| {
            let updated = request
                .await
                .map_err(|error| error_message(&error, t("Couldn't update the poster")))?;
            this.update(cx, |this, cx| this.changed(updated, cx)).ok();
            Ok(true)
        });
        run_feedback(self, |this| &mut this.poster, task, cx);
    }

    /// "Delete this clip?", optionally with its local copy; a kept copy
    /// takes over in the capture editor (`useServerBackedClipDelete`).
    fn request_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.row.clone() else { return };
        if !Self::access(&row, cx).1 {
            return;
        }
        let local = self.nav.local_item.clone();
        let fallback = self
            .nav
            .next
            .as_ref()
            .or(self.nav.prev.as_ref())
            .map(entry_route)
            .unwrap_or(Route::Library);
        let poster = self.media(&row, cx).poster;
        let editor = cx.weak_entity();
        let store = self.store.downgrade();
        DeleteDialog::open(
            t("Delete this clip?"),
            tf(
                "\"{title}\" will be removed from the server. This can't be undone.",
                &[("title", &row.title)],
            ),
            t("Delete clip"),
            t("Deleting..."),
            local
                .as_ref()
                .map(|_| (t("Also delete the local copy on this device"), true)),
            move |delete_local, window, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Err(t("Couldn't delete clip").to_string()));
                };
                set_deleting(&editor, true, cx);
                let (id, local, poster, fallback) = (
                    row.id.clone(),
                    local.clone(),
                    poster.clone(),
                    fallback.clone(),
                );
                let (editor, store) = (editor.clone(), store.clone());
                let request = {
                    let id = id.clone();
                    runtime::io(async move { api.delete_clip(&id).await })
                };
                window.spawn(cx, async move |cx| {
                    if let Err(error) = request.await {
                        cx.update(|_, cx| set_deleting(&editor, false, cx)).ok();
                        return Err(error_message(&error, t("Couldn't delete clip")));
                    }
                    store
                        .update(cx, |store, cx| store.remove_clip(&id, cx))
                        .ok();
                    cx.update(|_, cx| invalidate_clips(cx)).ok();
                    // The local copy is settled once the server delete lands.
                    if let Some(item) = local.clone()
                        && let Ok(finish) = cx.update(|_, cx| {
                            actions::finish_local_clip_delete(delete_local, item, id, cx)
                        })
                    {
                        finish.await;
                    }
                    cx.update(|window, cx| {
                        set_deleting(&editor, false, cx);
                        match local.filter(|_| !delete_local) {
                            Some(kept) => {
                                set_handoff_poster(&kept.id, poster, cx);
                                leave_to(Route::LibraryCapture { id: kept.id }, true, window, cx);
                            }
                            None => leave_to(fallback, true, window, cx),
                        }
                    })
                    .ok();
                    Ok(())
                })
            },
            window,
            cx,
        );
    }

    /// Saves the clip into the local library (`startClipDownload`). The
    /// runtime derives the download from the selected server and the clip id.
    fn start_download(&mut self, cx: &mut Context<Self>) {
        let (Some(row), Some(api), Some(desktop)) =
            (&self.row, AppState::api(cx), Desktop::runtime(cx))
        else {
            return;
        };
        if uuid::Uuid::parse_str(&row.id).is_err() {
            toast::error(t("Couldn't start the download"), cx);
            return;
        }
        let Some(cookie) = api.cookie() else { return };
        let origin = api.origin().clone();
        let request = json!({
            "clipId": row.id,
            "title": row.title,
            "sizeBytes": row.source_size_bytes,
            "durationMs": row.duration_ms,
            "width": row.width,
            "height": row.height,
            "gameName": row.game_ref.as_ref().map(|game| game.name.clone()).or(row.game.clone()),
        });
        let task = runtime::io(async move {
            desktop
                .download_clip(origin, cookie, request)
                .await
                .map_err(|error| anyhow::anyhow!(error))
        });
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .and_then(|value| Ok(serde_json::from_value::<DownloadState>(value)?));
            this.update(cx, |this, cx| {
                match result {
                    Ok(state) => this.download = Some(download_view(&state)),
                    Err(error) => {
                        toast::error(error_message(&error, t("Couldn't start the download")), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Follows a running download through the runtime's library events.
    fn follow_download(&mut self, cx: &mut Context<Self>) {
        let revision = cx.global::<Desktop>().library_revision;
        let changed = revision != self.seen_library_revision;
        self.seen_library_revision = revision;
        let downloading = self
            .download
            .as_ref()
            .is_some_and(|download| download.status == DownloadStatus::Downloading);
        if !changed || !downloading {
            return;
        }
        let id = self.id.clone();
        let list = Desktop::invoke("recording.listClipDownloads", Vec::new(), cx);
        cx.spawn(async move |this, cx| {
            let Ok(list) = list.await else { return };
            let downloads: Vec<DownloadState> = serde_json::from_value(list).unwrap_or_default();
            let Some(state) = downloads.into_iter().find(|state| state.clip_id == id) else {
                return;
            };
            this.update(cx, |this, cx| {
                this.download = Some(download_view(&state));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `ClipDownloadMenuItem`: shown in the desktop app when no local copy
    /// exists and the clip has media to download.
    fn download_entry(&self, row: &Clip, cx: &mut Context<Self>) -> Option<MenuEntry> {
        if Desktop::runtime(cx).is_none()
            || row.status != ClipStatus::Ready
            || row.playback_content_type.is_none()
        {
            return None;
        }
        let download = self.download.as_ref();
        let saved = download.is_some_and(|download| download.status == DownloadStatus::Completed);
        let downloading =
            download.is_some_and(|download| download.status == DownloadStatus::Downloading);
        let error = download.and_then(|download| download.error.clone());
        let (icon_name, label) = if saved {
            ("check", t("Saved on this device"))
        } else if let Some(error) = error {
            ("circle-alert", error.into())
        } else if downloading {
            let progress = download.map_or(0, |download| download.progress);
            let label = if progress > 0 {
                tf("Downloading {progress}%", &[("progress", &progress)])
            } else {
                t("Downloading…")
            };
            ("loader-circle", label)
        } else {
            ("download", t("Download"))
        };
        let editor = cx.weak_entity();
        Some(
            MenuEntry::item("location-download", label, move |_, cx| {
                editor.update(cx, |this, cx| this.start_download(cx)).ok();
            })
            .icon(icon_name)
            .disabled(saved || downloading),
        )
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = &self.body else { return };
        let screenshot_focused = body
            .screenshot
            .as_ref()
            .is_some_and(|(_, editor)| editor.read(cx).focus_handle().is_focused(window));
        if (!self.focus.is_focused(window) && !screenshot_focused) || dialog::any_open(cx) {
            return;
        }
        match shortcut(event, self.unsaved(cx)) {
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

    fn render_stage(&self, row: &Clip, media: &Media, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(body) = &self.body else {
            return Vec::new();
        };
        if row.media_kind == MediaKind::Image {
            if let (ClipStatus::Ready, Some((_, editor))) = (row.status, &body.screenshot) {
                return vec![editor.clone().into_any_element()];
            }
            let poster = poster_fill(&media.poster, cx).into_any_element();
            return vec![media_stage(media.aspect_ratio, vec![poster]).into_any_element()];
        }
        let mut overlays = vec![match &body.player {
            Some(player) => player.clone().into_any_element(),
            None => poster_fill(&media.poster, cx).into_any_element(),
        }];
        overlays.extend(nav_button(true, self.nav.prev.as_ref()));
        overlays.extend(nav_button(false, self.nav.next.as_ref()));
        let mut stage = vec![media_stage(media.aspect_ratio, overlays).into_any_element()];
        let volume = body
            .player
            .clone()
            .map(|player| VolumeControl::new(player).into_any_element());
        if Self::processing(row) {
            stage.push(processing_notice(row, volume, cx).into_any_element());
            return stage;
        }
        let mut trailing = Vec::new();
        if Self::access(row, cx).1 {
            trailing.push(self.poster_button(cx));
        }
        trailing.extend(volume);
        stage.push(transport_controls(&body.playback, trailing, cx).into_any_element());
        stage.push(trim_bar(&body.playback, &media.waveform, cx).into_any_element());
        stage
    }

    fn poster_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let (icon_name, label) = feedback_face(
            &self.poster.state,
            "image",
            t("Use frame as poster"),
            t("Updating…"),
            t("Poster updated"),
        );
        Button::new("set-poster")
            .ghost()
            .small()
            .when_some(icon_name, |this, name| this.icon(name))
            .loading(self.poster.pending())
            .label(label)
            .on_click(cx.listener(|this, _, _, cx| this.set_poster(cx)))
            .into_any_element()
    }

    fn render_sheet(&mut self, row: &Clip, cx: &mut Context<Self>) -> AnyElement {
        let (owner, can_manage) = Self::access(row, cx);
        let saving = self.save.pending();
        let visibility_pending = self.visibility.pending();
        let deleting = self.deleting;
        let Some(body) = &mut self.body else {
            return Empty.into_any_element();
        };
        let draft = draft_state(row, body, cx);
        let form_state = (saving || !can_manage, draft.title_invalid);
        if body.form_state != form_state {
            body.form_state = form_state;
            body.metadata.update(cx, |editor, cx| {
                editor.set_disabled(form_state.0, cx);
                editor.set_invalid(form_state.1, false, cx);
            });
        }
        if let Some((_, editor)) = &body.screenshot {
            let disabled = !owner || Self::processing(row) || body.image_saving;
            editor.update(cx, |editor, cx| editor.set_disabled(disabled, cx));
        }
        let body = self.body.as_ref().expect("the body was just checked");
        let can_save_media = Self::can_save_media(row, body, cx);
        let media_pending = body.trim_pending || body.image_saving;
        let metadata = body.metadata.clone();

        let profile = Intent::profile(row.privacy);
        let link = Intent::link(row.privacy);
        let feedback_intent = match self.active_intent {
            Some(intent) if self.visibility.state != Feedback::Idle => intent,
            _ => profile,
        };
        let profile_action = profile.action();
        let link_action = link.action();
        let feedback_action = feedback_intent.action();
        let dirty = draft.dirty();
        let primary_publishes = !dirty && !can_save_media;
        let primary_disabled = if primary_publishes {
            visibility_pending || deleting
        } else {
            draft.title_invalid || saving || media_pending
        };
        let label = if primary_publishes {
            if visibility_pending {
                feedback_action.pending_label.clone()
            } else {
                profile_action.label.clone()
            }
        } else if saving || media_pending {
            t("Saving…")
        } else {
            t("Save")
        };
        let state = if primary_publishes {
            &self.visibility.state
        } else {
            &self.save.state
        };
        let (primary_icon, primary_label) = feedback_face(
            state,
            if primary_publishes {
                profile_action.icon
            } else {
                "save"
            },
            label.clone(),
            label,
            if primary_publishes {
                feedback_action.success.clone()
            } else {
                t("Saved")
            },
        );

        let editor = cx.weak_entity();
        let mut entries = Vec::new();
        if !primary_publishes {
            let editor = editor.clone();
            entries.push(
                MenuEntry::item(
                    "clip-profile-visibility",
                    profile_action.label.clone(),
                    move |_, cx| {
                        editor
                            .update(cx, |this, cx| this.update_visibility(profile, cx))
                            .ok();
                    },
                )
                .icon(profile_action.icon)
                .disabled(visibility_pending),
            );
        }
        entries.push({
            let editor = editor.clone();
            MenuEntry::item(
                "clip-link-visibility",
                link_action.label.clone(),
                move |_, cx| {
                    editor
                        .update(cx, |this, cx| this.update_visibility(link, cx))
                        .ok();
                },
            )
            .icon(link_action.icon)
            .disabled(visibility_pending)
        });

        let local = self.nav.local_item.clone();
        let location = Location {
            label: if local.is_some() {
                t("Server + Device")
            } else {
                t("On Server")
            },
            icon: if local.is_some() { "monitor" } else { "cloud" },
            size_bytes: row.source_size_bytes,
            download: if local.is_some() {
                None
            } else {
                self.download_entry(row, cx)
            },
            local,
            allow_remove_local: true,
            delete: can_manage.then(|| LocationDelete {
                disabled: deleting || saving || visibility_pending,
                label: t("Delete clip"),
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
            .id("clip-sheet")
            .overflow_y_scroll()
            .smooth_scroll(None)
            .p_4()
            .gap_5()
            .child(metadata)
            .child(file_location(
                location,
                self.location_menu.is_open(),
                popup_toggle(editor.clone(), |this| &mut this.location_menu, true),
                popup_toggle(editor.clone(), |this| &mut this.location_menu, false),
                cx,
            ))
            .when(can_manage, |this| {
                this.child(
                    footer(cx)
                        .child(
                            Button::new("clip-cancel")
                                .ghost()
                                .label(t("Cancel"))
                                .disabled(deleting || saving || visibility_pending)
                                .on_click(|_, window, cx| {
                                    leave_to(Route::Library, false, window, cx)
                                }),
                        )
                        .child(SplitButton {
                            id: "clip-primary",
                            icon: primary_icon,
                            label: primary_label,
                            disabled: primary_disabled,
                            on_click: Rc::new({
                                let editor = editor.clone();
                                move |window, cx| {
                                    editor
                                        .update(cx, |this, cx| {
                                            if primary_publishes {
                                                this.update_visibility(profile, cx)
                                            } else {
                                                this.save(window, cx)
                                            }
                                        })
                                        .ok();
                                }
                            }),
                            menu_disabled: saving || deleting || visibility_pending,
                            menu_open: self.post_menu.is_open(),
                            on_toggle: Rc::new(popup_toggle(
                                editor.clone(),
                                |this| &mut this.post_menu,
                                true,
                            )),
                            on_dismiss: Rc::new(popup_toggle(
                                editor.clone(),
                                |this| &mut this.post_menu,
                                false,
                            )),
                            entries,
                        }),
                )
            })
            .into_any_element()
    }
}

impl Render for ClipEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("clip-editor")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(Self::key_down))
            .capture_any_mouse_down(
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            );
        let Some(row) = self.row.clone().filter(|row| row.id == self.id) else {
            if self.failed {
                return root.child(editor_message(
                    "video-off",
                    t("Clip not found"),
                    Some(t(
                        "It may have been deleted, or you may not have access to it.",
                    )),
                    cx,
                ));
            }
            return root.child(loading_state(cx));
        };
        let current = Current::Cloud(self.id.clone());
        self.nav = self
            .store
            .update(cx, |store, cx| store.navigation(&current, cx));
        let media = self.media(&row, cx);
        self.sync_body(&row, &media, window, cx);
        let stage = self.render_stage(&row, &media, cx);
        let sheet = self.render_sheet(&row, cx);
        root.child(editor_layout(stage, sheet))
    }
}

fn build_body(
    row: &Clip,
    key: (String, bool),
    window: &mut Window,
    cx: &mut Context<ClipEditor>,
) -> Body {
    let media_pending = row.status != ClipStatus::Ready;
    // Until the clip is ready the stage previews the linked local file
    // whole, so the server timeline's trim would not fit it.
    let initial_trim = row
        .trim_start_ms
        .zip(row.trim_end_ms)
        .filter(|_| !media_pending);
    // The editor timeline is the uncut source's; the seeded trim must fit
    // even when the source duration is missing.
    let duration = row
        .source_duration_ms
        .or(row.duration_ms)
        .unwrap_or(0)
        .max(initial_trim.map_or(0, |(_, end)| end));
    let can_trim = ClipEditor::can_trim(row, cx);
    let playback = cx.new(|cx| {
        TrimPlayback::new(
            duration as f64,
            initial_trim.map(|(start, end)| TrimRange {
                start_ms: start as f64,
                end_ms: end as f64,
            }),
            can_trim,
            cx,
        )
    });
    let seeded = seed_draft(row);
    let options = MetadataOptions {
        show_tags: true,
        disabled: false,
        focus_game: false,
    };
    let draft = seeded.clone();
    let metadata = cx.new(|cx| ClipMetadataEditor::new(draft, options, window, cx));
    Body {
        key,
        _subscriptions: vec![
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe(&metadata, |_, _, cx| cx.notify()),
        ],
        playback,
        player: None,
        metadata,
        seeded,
        screenshot: None,
        initial_trim,
        trim_pending: false,
        image_saving: false,
        form_state: (false, false),
    }
}

fn draft_state(row: &Clip, body: &Body, cx: &App) -> DraftState {
    DraftState::new(body.metadata.read(cx).draft(), &baseline(row))
}

fn set_deleting(editor: &WeakEntity<ClipEditor>, deleting: bool, cx: &mut App) {
    editor
        .update(cx, |this, cx| {
            this.deleting = deleting;
            cx.notify();
        })
        .ok();
}

/// Opens or dismisses one of the editor's menus.
fn popup_toggle(
    editor: WeakEntity<ClipEditor>,
    field: fn(&mut ClipEditor) -> &mut Popup,
    open: bool,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |_, cx| {
        editor
            .update(cx, |this, cx| {
                let popup = field(this);
                if open {
                    popup.toggle();
                } else {
                    popup.dismiss();
                }
                cx.notify();
            })
            .ok();
    }
}

/// The form's starting values for a row (`useClipRowMetadataDraft`).
fn seed_draft(row: &Clip) -> ClipMetadataDraft {
    ClipMetadataDraft {
        title: row.title.clone(),
        description: row.description.clone().unwrap_or_default(),
        game: row.game_ref.clone(),
        mentions: row.mentions.clone(),
        tags: row.tags.clone(),
    }
}

/// What the row has saved.
fn baseline(row: &Clip) -> Baseline {
    Baseline {
        title: row.title.clone(),
        description: row.description.clone().unwrap_or_default(),
        game_id: row.game_ref.as_ref().map(|game| game.id.clone()),
        mention_ids: row.mentions.iter().map(|user| user.id.clone()).collect(),
        tags: row.tags.clone(),
    }
}

fn download_view(state: &DownloadState) -> Download {
    let progress = match (&state.status, state.total_bytes) {
        (DownloadStatus::Downloading, Some(total)) if total > 0 => {
            (state.received_bytes * 100 / total).min(99)
        }
        _ => 0,
    };
    Download {
        status: state.status.clone(),
        progress,
        error: state.error.clone(),
    }
}

/// `encodeStageLabel`.
fn encode_stage_label(row: &Clip) -> SharedString {
    match row.encode_stage.as_deref() {
        Some("downloading") => t("Downloading"),
        Some("encoding") => t("Encoding"),
        Some("finalizing") => t("Finalizing"),
        _ => t("Processing"),
    }
}

/// Encode progress under the stage (`ClipProcessingNotice`), with the label
/// and bar the cards and the watch overlay use.
fn processing_notice(row: &Clip, volume: Option<AnyElement>, cx: &App) -> Div {
    let p = cx.palette().clone();
    // The server caps progress at 99 until the clip is ready.
    let progress = row.encode_progress.floor().clamp(0., 100.);
    let indeterminate = progress <= 0.;
    let label = if row.status == ClipStatus::Ready && row.encode_stage.is_none() {
        t("Re-encoding")
    } else {
        encode_stage_label(row)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(spinner(16., p.foreground_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .fs_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.foreground)
                        .child(label),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .h(px(3.))
                                .overflow_hidden()
                                .rounded_full()
                                .bg(p.foreground.opacity(0.1))
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left_0()
                                        .rounded_full()
                                        .bg(p.accent)
                                        .w(relative(if indeterminate {
                                            1. / 3.
                                        } else {
                                            progress / 100.
                                        })),
                                ),
                        )
                        .when(!indeterminate, |this| {
                            this.child(
                                div()
                                    .w(px(32.))
                                    .flex_none()
                                    .text_right()
                                    .fs_2xs()
                                    .text_color(p.foreground_faint)
                                    .child(format!("{progress}%")),
                            )
                        }),
                ),
        )
        .children(volume)
}
