//! The library grid's cards (`LibraryCaptureCard`, `UploadedClipCard`): the
//! default `ClipCard` without an author, whose meta line shows where the
//! capture lives and how visible it is.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::data::{ItemView, LibraryItem, privacy_badge};
use crate::api::{Clip, MediaFilter, ThumbWidth};
use crate::app::AppState;
use crate::components::clip_card::game_label_icon;
use crate::format;
use crate::router::Route;
use crate::shell::navigate;
use crate::theme::ActivePalette;
use crate::ui::{RADIUS_MD, TextScale, avatar_colors, icon_sized, meta_separator};
use crate::upload::queue::{QueueItem, QueueKind};

pub type OnOpen = Box<dyn Fn(&mut Window, &mut App)>;

/// The upload queue's rows by the clip and the capture they move
/// (`transferMaps`), so a card shows the queue's poster mid-transfer.
#[derive(Default)]
pub struct Transfers {
    by_clip_id: HashMap<String, QueueItem>,
    by_local_capture_id: HashMap<String, QueueItem>,
}

impl Transfers {
    pub fn new(queue: Vec<QueueItem>) -> Self {
        let mut transfers = Self::default();
        for item in queue {
            match item.kind {
                QueueKind::Upload => {
                    if let Some(capture_id) = item.local_capture_id.clone() {
                        transfers
                            .by_local_capture_id
                            .insert(capture_id, item.clone());
                    }
                    transfers.by_clip_id.insert(item.id.clone(), item);
                }
                QueueKind::Download => {
                    if let Some(clip_id) = item.id.strip_prefix("download:") {
                        transfers.by_clip_id.insert(clip_id.to_owned(), item);
                    }
                }
            }
        }
        transfers
    }

    /// The transfer of a local capture: its clip's, else its upload's.
    pub fn for_capture(&self, item: &LibraryItem) -> Option<&QueueItem> {
        item.uploaded_clip_id
            .as_ref()
            .and_then(|id| self.by_clip_id.get(id))
            .or_else(|| self.by_local_capture_id.get(&item.id))
    }

    pub fn for_clip(&self, id: &str) -> Option<&QueueItem> {
        self.by_clip_id.get(id)
    }
}

/// The card for a capture that only lives on this device.
pub fn capture_card(
    view: &ItemView,
    transfer: Option<&QueueItem>,
    on_open: OnOpen,
    cx: &mut App,
) -> AnyElement {
    let item = &view.item;
    let thumb = thumb(
        &[
            transfer.and_then(|transfer| transfer.thumb_url.clone()),
            transfer.and_then(|transfer| transfer.thumb_fallback_url.clone()),
            item.thumbnail_url.clone(),
        ],
        &[
            transfer.and_then(|transfer| transfer.thumb_blurhash.clone()),
            item.thumb_blur_hash.clone(),
        ],
        &format!("{}:{}", item.group_label, item.id),
        cx,
    );
    card(
        &item.id,
        &item.title,
        Some(view.display_game_name.as_str()).filter(|name| !name.is_empty()),
        view.display_game_icon_url.as_deref(),
        view.game_slug.clone(),
        None,
        &item.created_at,
        thumb,
        on_open,
        cx,
    )
}

/// The card for a clip on the server, showing the queue's poster while it
/// transfers and falling back to its local copy's while the server's is
/// missing.
pub fn uploaded_card(
    row: &Clip,
    local: Option<&LibraryItem>,
    transfer: Option<&QueueItem>,
    on_open: OnOpen,
    cx: &mut App,
) -> AnyElement {
    let server_thumb = row
        .thumb_key
        .as_ref()
        .and(AppState::api(cx))
        .map(|api| api.clip_thumbnail_url(row, ThumbWidth::W640));
    let thumb = thumb(
        &[
            transfer.and_then(|transfer| transfer.thumb_url.clone()),
            transfer.and_then(|transfer| transfer.thumb_fallback_url.clone()),
            server_thumb,
            local.and_then(|item| item.thumbnail_url.clone()),
        ],
        &[
            transfer.and_then(|transfer| transfer.thumb_blurhash.clone()),
            row.thumb_blur_hash.clone(),
            local.and_then(|item| item.thumb_blur_hash.clone()),
        ],
        row.game_id.as_deref().unwrap_or(&row.id),
        cx,
    );
    let game = row.game_ref.as_ref();
    card(
        &row.id,
        &row.title,
        row.game_name(),
        game.and_then(|game| game.icon_url.as_deref()),
        game.map(|game| game.slug.clone()),
        Some(row.privacy),
        &row.created_at,
        thumb,
        on_open,
        cx,
    )
}

/// The first still that has loaded, over the first blurhash, over the
/// pastel gradient `seed` picks (`ClipCardThumb`, `MediaPlaceholder`).
pub fn thumb(urls: &[Option<String>], blurs: &[Option<String>], seed: &str, cx: &mut App) -> Div {
    let loaded = urls
        .iter()
        .flatten()
        .find_map(|url| crate::images::remote(url, cx));
    let blur = blurs
        .iter()
        .flatten()
        .find_map(|hash| crate::images::blurhash(hash, cx));
    let (from, _) = avatar_colors(seed);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .rounded(px(RADIUS_MD))
        .map(|this| match (loaded, blur) {
            (Some(image), _) => this.child(
                img(image)
                    .size_full()
                    .rounded(px(RADIUS_MD))
                    .object_fit(ObjectFit::Contain),
            ),
            (None, Some(blur)) => this.child(
                img(blur)
                    .size_full()
                    .rounded(px(RADIUS_MD))
                    .object_fit(ObjectFit::Fill),
            ),
            (None, None) => this.bg(from.opacity(0.5)),
        })
}

#[allow(clippy::too_many_arguments)]
fn card(
    id: &str,
    title: &str,
    game: Option<&str>,
    game_icon: Option<&str>,
    game_slug: Option<String>,
    privacy: Option<crate::api::Privacy>,
    created_at: &str,
    thumb: Div,
    on_open: OnOpen,
    cx: &mut App,
) -> AnyElement {
    let p = cx.palette().clone();
    let (badge_icon, badge_label) = privacy_badge(privacy);
    let game_label = game.map(|name| {
        div()
            .id(SharedString::from(format!("library-game-{id}")))
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .line_height(px(20.))
            .text_color(p.accent)
            .when_some(game_slug, |this, slug| {
                this.cursor_pointer()
                    .hover(|style| style.underline())
                    .on_click(move |_, window, cx| {
                        navigate(
                            Route::Game {
                                slug: slug.clone(),
                                media: MediaFilter::Video,
                            },
                            window,
                            cx,
                        )
                    })
            })
            .child(game_label_icon(game_icon, 14., p.foreground_faint, cx))
            .child(div().truncate().child(name.to_owned()))
    });
    div()
        .id(SharedString::from(format!("library-card-{id}")))
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w_0()
        .child(
            div()
                .id(SharedString::from(format!("library-thumb-{id}")))
                .relative()
                .w_full()
                .aspect_ratio(16. / 9.)
                .cursor_pointer()
                .on_click(move |_, window, cx| on_open(window, cx))
                .child(thumb),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                // The web's flex title inside the title button sits 6px lower
                // than a plain title line.
                .pt(px(6.))
                .child(
                    div()
                        .truncate()
                        .fs_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.foreground)
                        .child(title.to_owned()),
                )
                .when_some(game_label, |this, game| {
                    this.child(div().flex().min_w_0().items_center().fs_base().child(game))
                })
                .child(
                    div()
                        .mt(px(2.))
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .fs_sm()
                        .line_height(px(20.))
                        .text_color(p.foreground_faint)
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_1()
                                .opacity(0.8)
                                .text_color(p.foreground_muted)
                                .child(icon_sized(badge_icon, 12., p.foreground_muted))
                                .child(badge_label),
                        )
                        .child(meta_separator(p.foreground_faint))
                        .child(div().truncate().child(format::relative_time(created_at))),
                ),
        )
        .into_any_element()
}
