//! The details column (`ClipDetailsPanel` and `ClipMeta`): the title, stats,
//! share, more and close actions, the uploader and game, mentions, the
//! description and tags, then the recommended videos.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Deserialize;
use serde_json::json;

use super::{ClipDeleted, ClipViewer};
use crate::api::{Clip, ClipStatus, Privacy, UserSummary};
use crate::app::AppState;
use crate::components::clip_card::{
    CardVariant, OpenClip, author_route, clip_card, game_label_icon, game_route,
};
use crate::components::metadata::privacy_option;
use crate::desktop::Desktop;
use crate::format;
use crate::i18n::{t, tf, tp};
use crate::router::{ProfileTab, Route};
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ConfirmDialog, ModalView};
use crate::ui::menu::{Menu, MenuEntry, Popup};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::toast;
use crate::ui::{
    Button, ButtonSize, EmptySize, RADIUS_LG, RADIUS_MD, RADIUS_SM, TextScale, avatar,
    content_empty_state, icon, spinner,
};

/// How long the share button shows its check (`useActionFeedback`).
const SHARE_FEEDBACK: Duration = Duration::from_millis(1400);

#[derive(Default)]
pub(super) struct Details {
    recommendations: Recommendations,
    /// The share link was just copied.
    copied: Option<Task<()>>,
    more: Popup,
    /// This clip's download into the capture library, when the host has one.
    download: Option<Download>,
    download_error: Option<SharedString>,
    download_starting: bool,
    downloads_revision: u64,
    pub(super) re_encoding: bool,
    reannouncing: bool,
    /// The description hashtag under the pointer, underlined.
    hovered_hashtag: Option<usize>,
}

#[derive(Default)]
enum Recommendations {
    #[default]
    Loading,
    Failed,
    Ready(Vec<Clip>),
}

impl Details {
    pub(super) fn more_open(&self) -> bool {
        self.more.is_open()
    }

    pub(super) fn close_more(&mut self) {
        self.more.dismiss();
    }
}

/// An entry of `recording.listClipDownloads` (`RecordingLibraryDownload`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Download {
    clip_id: String,
    status: DownloadStatus,
    received_bytes: u64,
    total_bytes: Option<u64>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum DownloadStatus {
    Downloading,
    Completed,
    Failed,
}

/// Follows the capture library, so a running download's progress shows.
pub(super) fn observe_downloads(cx: &mut Context<ClipViewer>) -> Subscription {
    cx.observe_global::<Desktop>(|this, cx| {
        if cx.global::<Desktop>().library_revision != this.details.downloads_revision {
            this.load_downloads(cx);
        }
    })
}

/// Runs `f` on the viewer from a menu item or dialog callback.
fn on_viewer(
    viewer: &WeakEntity<ClipViewer>,
    f: impl Fn(&mut ClipViewer, &mut Window, &mut Context<ClipViewer>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let viewer = viewer.clone();
    move |window, cx| {
        viewer.update(cx, |this, cx| f(this, window, cx)).ok();
    }
}

impl ClipViewer {
    pub(super) fn load_recommendations(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.details.recommendations = Recommendations::Loading;
        let generation = self.generation;
        let id = self.clip.id.clone();
        let task = runtime::io(async move { api.recommendations(&id).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.details.recommendations = match result {
                    Ok(page) => Recommendations::Ready(page.items),
                    Err(error) => {
                        log::warn!("Could not load recommendations: {error:#}");
                        Recommendations::Failed
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn load_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(desktop) = cx.try_global::<Desktop>() else {
            return;
        };
        self.details.downloads_revision = desktop.library_revision;
        if Desktop::runtime(cx).is_none() {
            return;
        }
        let generation = self.generation;
        let id = self.clip.id.clone();
        let task = Desktop::invoke("recording.listClipDownloads", Vec::new(), cx);
        cx.spawn(async move |this, cx| {
            let Ok(list) = task.await else { return };
            let download = serde_json::from_value::<Vec<Download>>(list)
                .ok()
                .and_then(|list| list.into_iter().find(|download| download.clip_id == id));
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.details.download = download;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Saves the clip into the capture library through the host
    /// (`startClipDownload`). The host derives the download URL from the
    /// selected server and the clip id.
    fn start_download(&mut self, cx: &mut Context<Self>) {
        let clip = &self.clip;
        if self.details.download_starting || uuid::Uuid::parse_str(&clip.id).is_err() {
            return;
        }
        let (Some(api), Some(host)) = (AppState::api(cx), Desktop::runtime(cx)) else {
            return;
        };
        let Some(cookie) = api.cookie() else { return };
        let request = json!({
            "clipId": clip.id,
            "title": clip.title,
            "sizeBytes": clip.source_size_bytes,
            "durationMs": clip.duration_ms,
            "width": clip.width,
            "height": clip.height,
            "gameName": clip.game_name(),
        });
        let origin = api.origin().clone();
        let task = runtime::io(async move {
            host.download_clip(origin, cookie, request)
                .await
                .map_err(anyhow::Error::msg)
        });
        self.details.download_starting = true;
        self.details.download_error = None;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let current = this.generation == generation;
                match result {
                    Ok(download) => {
                        if current {
                            this.details.download = serde_json::from_value(download).ok();
                        }
                    }
                    // Toasted, and the menu item keeps it as its label until
                    // the next try (`ClipDownloadMenuItem`).
                    Err(error) => {
                        let message = error_message(&error, "Couldn't start the download");
                        toast::error(message.clone(), cx);
                        if current {
                            this.details.download_error = Some(message);
                        }
                    }
                }
                if current {
                    this.details.download_starting = false;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Copies the clip's public link (`useClipShare`).
    fn share(&mut self, cx: &mut Context<Self>) {
        if self.clip.privacy == Privacy::Private {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(api.clip_share_url(&self.clip)));
        self.details.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHARE_FEEDBACK).await;
            this.update(cx, |this, cx| {
                this.details.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Queues a fresh encode (`useReEncodeClipMutation`); the failed state's
    /// Retry runs it too.
    pub(super) fn re_encode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.details.re_encoding {
            return;
        }
        self.details.re_encoding = true;
        let generation = self.generation;
        let id = self.clip.id.clone();
        let task = runtime::io(async move { api.re_encode(&id).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                // Settled either way (`invalidateClipCaches`).
                crate::pages::invalidate_clips(cx);
                if let Err(error) = &result {
                    toast::error(error_message(error, "Couldn't start re-encode"), cx);
                }
                if this.generation != generation {
                    return;
                }
                this.details.re_encoding = false;
                if let Ok(clip) = result {
                    this.clip = clip;
                    this.sync_media(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reannounce(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.details.reannouncing {
            return;
        }
        self.details.reannouncing = true;
        let generation = self.generation;
        let id = self.clip.id.clone();
        let task = runtime::io(async move { api.reannounce(&id).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(()) => toast::success(t("Clip announcement queued"), cx),
                    Err(error) => {
                        toast::error(error_message(error, "Couldn't reannounce clip"), cx)
                    }
                }
                if this.generation == generation {
                    this.details.reannouncing = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks first, then deletes the clip, closes the viewer, and tells the
    /// page behind it (`useClipViewerDelete`).
    fn request_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = cx.entity().downgrade();
        let id = self.clip.id.clone();
        let title = self.clip.title.clone();
        ConfirmDialog::open(
            t("Delete this clip?"),
            tf(
                "\"{title}\" will be removed from the server. This can't be undone.",
                &[("title", &title)],
            ),
            t("Delete clip"),
            true,
            move |window, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Err(t("Couldn't delete clip").to_string()));
                };
                let id = id.clone();
                let viewer = viewer.clone();
                let task = runtime::io({
                    let id = id.clone();
                    async move { api.delete_clip(&id).await }
                });
                window.spawn(cx, async move |cx| {
                    let result = task.await;
                    cx.update(|window, cx| {
                        if result.is_ok() {
                            cx.set_global(ClipDeleted(id));
                            if let Some(viewer) = viewer.upgrade() {
                                dialog::close(viewer.entity_id(), window, cx);
                            }
                        }
                        // Settled either way (`invalidateClipCaches`).
                        crate::pages::invalidate_clips(cx);
                    })
                    .ok();
                    result
                        .map_err(|error| error_message(&error, "Couldn't delete clip").to_string())
                })
            },
            window,
            cx,
        );
    }

    /// Leaves the viewer for another page, as the web's links do.
    fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        crate::shell::navigate(route, window, cx);
    }

    pub(super) fn details_panel(
        &mut self,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = cx.palette().clone();
        let meta = self.meta(window, cx);
        let recommendations = self.recommendations(cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(24.))
            .w(px(super::SIDEBAR))
            .h_full()
            .min_h_0()
            .text_color(p.foreground)
            // The metadata is pinned and only the recommendations scroll;
            // long user text scrolls inside its own capped block.
            .child(
                div()
                    .id("clip-meta")
                    .flex_none()
                    .max_h(px((height - 160.).max(0.)))
                    .overflow_y_scroll()
                    .smooth_scroll(None)
                    .px(px(20.))
                    .pt(px(20.))
                    .child(meta),
            )
            .child(
                div()
                    .id("clip-recommendations")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .smooth_scroll(None)
                    .px(px(20.))
                    .pb(px(20.))
                    .child(recommendations),
            )
    }

    /// `ClipMeta`.
    fn meta(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let clip = self.clip.clone();
        let views = format!(
            "{} {}",
            format::count(clip.view_count),
            tp(clip.view_count, "view", "views", &[])
        );
        let description = clip
            .description
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(8.))
                                    .gap_y(px(4.))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .fs_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.foreground)
                                            .child(clip.title.clone()),
                                    )
                                    .when(clip.privacy != Privacy::Public, |this| {
                                        this.child(privacy_badge(clip.privacy, cx))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(6.))
                                    .fs_xs()
                                    .text_color(p.foreground_dim)
                                    .child(views)
                                    .child("·")
                                    .child(format::relative_time(clip.posted_at())),
                            ),
                    )
                    .child(self.actions(window, cx)),
            )
            .child(self.uploader(cx))
            .when(!clip.mentions.is_empty(), |this| {
                this.child(self.mentions(cx))
            })
            .when_some(description, |this, text| {
                this.child(self.description(text, cx))
            })
            .when(!clip.tags.is_empty(), |this| this.child(self.tags(cx)))
    }

    /// Share, the more menu, and close.
    fn actions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let private = self.clip.privacy == Privacy::Private;
        let share: AnyElement = if self.details.copied.is_some() {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .child(icon("check").size(px(16.)).text_color(p.success))
                .into_any_element()
        } else {
            Button::new("clip-share")
                .ghost()
                .size(ButtonSize::Icon)
                .icon("share-2")
                .icon_size(16.)
                .disabled(private)
                .when(private, |this| this.tooltip(t("Clip link is disabled")))
                .on_click(cx.listener(|this, _, _, cx| this.share(cx)))
                .into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .my(px(-4.))
            .child(share)
            .children(self.more_menu(window, cx))
            .child(
                Button::new("clip-close")
                    .ghost()
                    .size(ButtonSize::Icon)
                    .icon("x")
                    .icon_size(16.)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
    }

    /// `ClipActionsMenu`: download for anyone who can access the clip, then
    /// edit, the admin actions and delete for owners and admins.
    fn more_menu(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let clip = &self.clip;
        let admin = AppState::is_admin(cx);
        let owner = AppState::user(cx).is_some_and(|user| user.id == clip.author_id);
        let can_manage = owner || admin;
        let can_download = Desktop::runtime(cx).is_some()
            && clip.status == ClipStatus::Ready
            && clip.playback_content_type.is_some();
        if !can_manage && !can_download {
            return None;
        }
        let open = self.details.more.is_open();
        let trigger = Button::new("clip-more")
            .ghost()
            .size(ButtonSize::Icon)
            .icon("ellipsis-vertical")
            .icon_size(16.)
            .on_click(cx.listener(|this, _, _, cx| {
                this.details.more.toggle();
                cx.notify();
            }));
        let menu = open.then(|| {
            let viewer = cx.entity().downgrade();
            let mut entries = Vec::new();
            if can_download {
                entries.push(self.download_entry(&viewer));
            }
            if can_manage {
                if can_download {
                    entries.push(MenuEntry::Separator);
                }
                let id = clip.id.clone();
                entries.push(
                    MenuEntry::item(
                        "clip-edit",
                        t("Edit"),
                        on_viewer(&viewer, move |this, window, cx| {
                            this.go(Route::LibraryClip { id: id.clone() }, window, cx)
                        }),
                    )
                    .icon("pencil"),
                );
                if admin {
                    if matches!(clip.status, ClipStatus::Failed | ClipStatus::Ready) {
                        let label = if clip.encode_active {
                            t("Re-encoding")
                        } else {
                            t("Re-encode")
                        };
                        entries.push(
                            MenuEntry::item(
                                "clip-re-encode",
                                label,
                                on_viewer(&viewer, Self::re_encode),
                            )
                            .icon("refresh-cw")
                            .disabled(clip.encode_active || self.details.re_encoding),
                        );
                    }
                    if clip.status == ClipStatus::Ready && clip.privacy == Privacy::Public {
                        let label = if self.details.reannouncing {
                            t("Queuing announcement…")
                        } else {
                            t("Reannounce")
                        };
                        entries.push(
                            MenuEntry::item(
                                "clip-reannounce",
                                label,
                                on_viewer(&viewer, |this, _, cx| this.reannounce(cx)),
                            )
                            .icon("megaphone")
                            .disabled(clip.encode_active || self.details.reannouncing),
                        );
                    }
                }
                entries.push(MenuEntry::Separator);
                entries.push(
                    MenuEntry::item(
                        "clip-delete",
                        t("Delete"),
                        on_viewer(&viewer, Self::request_delete),
                    )
                    .icon("trash")
                    .destructive(),
                );
            }
            Menu::new(
                "clip-more-menu",
                on_viewer(&viewer, |this, _, cx| {
                    this.details.more.dismiss();
                    cx.notify();
                }),
            )
            .min_width(224.)
            .entries(entries)
        });
        Some(div().relative().child(trigger).children(menu))
    }

    /// The download item (`ClipDownloadMenuItem`), with the download's state.
    fn download_entry(&self, viewer: &WeakEntity<ClipViewer>) -> MenuEntry {
        let download = self.details.download.as_ref();
        let saved = download.is_some_and(|download| download.status == DownloadStatus::Completed);
        let downloading = self.details.download_starting
            || download.is_some_and(|download| download.status == DownloadStatus::Downloading);
        let progress = download
            .filter(|download| download.status == DownloadStatus::Downloading)
            .and_then(|download| {
                let total = download.total_bytes.filter(|total| *total > 0)?;
                Some((download.received_bytes * 100 / total).min(99))
            })
            .unwrap_or(0);
        let (glyph, label) = if saved {
            ("check", t("Saved on this device"))
        } else if let Some(error) = &self.details.download_error {
            ("circle-alert", error.clone())
        } else if downloading && progress > 0 {
            (
                "loader-circle",
                tf("Downloading {progress}%", &[("progress", &progress)]),
            )
        } else if downloading {
            ("loader-circle", t("Downloading…"))
        } else {
            ("download", t("Download"))
        };
        MenuEntry::item(
            "clip-download",
            label,
            on_viewer(viewer, |this, _, cx| this.start_download(cx)),
        )
        .icon(glyph)
        .disabled(saved || downloading)
    }

    /// The uploader and the game, each a link.
    fn uploader(&mut self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let clip = &self.clip;
        let image = clip
            .author_image
            .as_deref()
            .and_then(|image| AppState::api(cx).map(|api| api.resolve(image)));
        // `clipGameLabel`.
        let game_name: SharedString = clip
            .game_name()
            .map(|name| SharedString::from(name.to_owned()))
            .unwrap_or_else(|| t("Uncategorised"));
        let game_icon = clip
            .game_ref
            .as_ref()
            .and_then(|game| game.icon_url.clone().or(game.logo_url.clone()));
        let author = author_route(clip);
        let game = game_route(clip);
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .id("clip-author")
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .fs_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(|style| style.text_color(p.accent))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.go(author.clone(), window, cx)),
                    )
                    .child(avatar(&clip.author_id, image.as_deref(), 28., cx))
                    .child(div().truncate().child(clip.author_username.clone())),
            )
            .child(div().flex_none().text_color(p.foreground_faint).child("·"))
            .child(
                div()
                    .id("clip-game")
                    .flex()
                    .min_w_0()
                    .max_w(relative(0.5))
                    .items_center()
                    .gap(px(6.))
                    .fs_sm()
                    .text_color(p.foreground_muted)
                    .child(game_label_icon(
                        game_icon.as_deref(),
                        14.,
                        p.foreground_faint,
                        cx,
                    ))
                    .child(div().truncate().child(game_name))
                    .when_some(game, |this, route| {
                        this.cursor_pointer()
                            .hover(|style| style.text_color(p.accent))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go(route.clone(), window, cx)
                            }))
                    }),
            )
    }

    /// `ClipMentionsRow`: up to three avatars and who the clip is with.
    fn mentions(&mut self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let mentions = self.clip.mentions.clone();
        let first = mentions[0].clone();
        let others = mentions.len() as u64 - 1;
        let api = AppState::api(cx);
        let mut group = div().id("clip-mentions").flex().cursor_pointer();
        for (index, user) in mentions.iter().take(3).enumerate() {
            let image = user
                .image
                .as_deref()
                .and_then(|image| api.as_ref().map(|api| api.resolve(image)));
            group = group.child(
                div()
                    .when(index > 0, |this| this.ml(px(-8.)))
                    .rounded_full()
                    .border_2()
                    .border_color(p.background)
                    .child(avatar(&user.id, image.as_deref(), 20., cx)),
            );
        }
        let username = first.username.clone();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(2.))
            .child(
                group
                    .hover(|style| style.opacity(0.8))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        MentionsDialog::open(mentions.clone(), window, cx)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .fs_xs()
                    .text_color(p.foreground_muted)
                    .child(format!("{} ", t("with")))
                    .child(
                        div()
                            .id("clip-mention-first")
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(|style| style.text_color(p.accent))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go(profile(&username), window, cx)
                            }))
                            .child(first.username.clone()),
                    )
                    .when(others > 0, |this| {
                        this.child(tf(
                            " and {count} {label}",
                            &[
                                ("count", &others),
                                ("label", &tp(others, "other", "others", &[])),
                            ],
                        ))
                    }),
            )
    }

    /// The description, with its hashtags as links (`renderHashtagTokens`).
    fn description(&mut self, text: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let tags = hashtags(text);
        let ranges: Vec<Range<usize>> = tags.iter().map(|(range, _)| range.clone()).collect();
        let hovered = self.details.hovered_hashtag;
        let styled = StyledText::new(text.to_owned()).with_highlights(
            ranges.iter().enumerate().map(|(index, range)| {
                (
                    range.clone(),
                    HighlightStyle {
                        color: Some(p.accent),
                        underline: (hovered == Some(index)).then(|| UnderlineStyle {
                            thickness: px(1.),
                            ..UnderlineStyle::default()
                        }),
                        ..HighlightStyle::default()
                    },
                )
            }),
        );
        let hover_ranges = ranges.clone();
        let hover_viewer = cx.entity().downgrade();
        let viewer = cx.entity().downgrade();
        div()
            .max_w(px(768.))
            .fs_sm()
            .line_height(px(13. * 1.625))
            .text_color(p.foreground_muted)
            .child(
                InteractiveText::new("clip-description", styled)
                    .on_click(ranges, move |index, window, cx| {
                        let tag = tags[index].1.clone();
                        viewer
                            .update(cx, |this, cx| this.go(Route::Tag { tag }, window, cx))
                            .ok();
                    })
                    // Underlines the hashtag under the pointer (`hover:underline`).
                    .on_hover(move |char_index, _, _, cx| {
                        let hashtag = char_index.and_then(|char_index| {
                            hover_ranges
                                .iter()
                                .position(|range| range.contains(&char_index))
                        });
                        hover_viewer
                            .update(cx, |this, cx| {
                                if this.details.hovered_hashtag != hashtag {
                                    this.details.hovered_hashtag = hashtag;
                                    cx.notify();
                                }
                            })
                            .ok();
                    }),
            )
    }

    /// `ClipTagsRow`: a chip per hashtag.
    fn tags(&mut self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .pt(px(2.))
            .children(self.clip.tags.clone().into_iter().map(|tag| {
                div()
                    .id(SharedString::from(format!("clip-tag-{tag}")))
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface_raised)
                    .fs_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.foreground_muted)
                    .cursor_pointer()
                    .hover(|style| style.border_color(p.border_strong).text_color(p.foreground))
                    .child(format!("#{tag}"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(Route::Tag { tag: tag.clone() }, window, cx)
                    }))
            }))
    }

    /// "Recommended videos", as compact cards that open in the viewer.
    fn recommendations(&mut self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let body: AnyElement = match &self.details.recommendations {
            Recommendations::Loading => spinner(20., p.foreground_muted).into_any_element(),
            Recommendations::Failed => div()
                .flex()
                .flex_col()
                .items_start()
                .fs_sm()
                .text_color(p.foreground_muted)
                .child(t("Couldn't load recommendations"))
                .child(
                    Button::new("recommendations-retry")
                        .ghost()
                        .small()
                        .label(t("Retry"))
                        .on_click(cx.listener(|this, _, _, cx| this.load_recommendations(cx))),
                )
                .into_any_element(),
            Recommendations::Ready(clips) if clips.is_empty() => content_empty_state(
                &format!("recommendations-{}-empty", self.clip.id),
                t("No other videos yet"),
                None,
                EmptySize::Sm,
                cx,
            )
            .into_any_element(),
            Recommendations::Ready(clips) => {
                let clips = clips.clone();
                let viewer = cx.entity().downgrade();
                let list = clips.clone();
                let open: OpenClip = Rc::new(move |clip: &Clip, window, cx| {
                    let (clip, list) = (clip.clone(), list.clone());
                    viewer
                        .update(cx, |this, cx| this.show(clip, Some(list), window, cx))
                        .ok();
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .children(
                        clips
                            .iter()
                            .map(|clip| clip_card(clip, CardVariant::Compact, open.clone(), cx)),
                    )
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .pt(px(20.))
            .border_t_1()
            .border_color(p.border)
            .child(
                div()
                    .fs_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.foreground)
                    .child(t("Recommended videos")),
            )
            .child(body)
    }
}

/// `ClipVisibilityBadge`.
fn privacy_badge(privacy: Privacy, cx: &App) -> Div {
    let p = cx.palette().clone();
    let (glyph, label) = privacy_option(privacy);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(20.))
        .px(px(6.))
        .rounded(px(RADIUS_SM))
        .bg(p.surface_raised)
        .fs_xs()
        .line_height(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.foreground_muted)
        .child(icon(glyph).size(px(12.)))
        .child(label)
}

fn profile(username: &str) -> Route {
    Route::Profile {
        username: username.to_owned(),
        tab: ProfileTab::Clips,
    }
}

/// The server's message, else `fallback` (`errorMessage`).
fn error_message(error: &anyhow::Error, fallback: &str) -> SharedString {
    match error.to_string() {
        message if message.is_empty() => t(fallback),
        message => message.into(),
    }
}

/// Each `#tag` in `text` (letters, digits, underscores), by byte range, with
/// the lowercased tag it links to.
fn hashtags(text: &str) -> Vec<(Range<usize>, String)> {
    let mut tags = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, char)) = chars.next() {
        if char != '#' {
            continue;
        }
        let mut end = start + 1;
        while let Some(&(index, next)) = chars.peek() {
            if !(next.is_alphanumeric() || next == '_') {
                break;
            }
            end = index + next.len_utf8();
            chars.next();
        }
        if end > start + 1 {
            tags.push((start..end, text[start + 1..end].to_lowercase()));
        }
    }
    tags
}

/// The full list of tagged users (`MentionsListDialog`).
struct MentionsDialog {
    mentions: Vec<UserSummary>,
}

impl MentionsDialog {
    fn open(mentions: Vec<UserSummary>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|_| Self { mentions });
        dialog::open(view, window, cx);
    }
}

impl ModalView for MentionsDialog {}

impl Render for MentionsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let api = AppState::api(cx);
        let rows: Vec<_> = self
            .mentions
            .iter()
            .map(|user| {
                let image = user
                    .image
                    .as_deref()
                    .and_then(|image| api.as_ref().map(|api| api.resolve(image)));
                let username = user.username.clone();
                let name = user
                    .display_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| user.username.clone());
                div()
                    .id(SharedString::from(format!("mention-{}", user.id)))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(8.))
                    .rounded(px(RADIUS_MD))
                    .fs_sm()
                    .cursor_pointer()
                    .hover(|style| style.bg(p.surface_raised))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        // Leaving for the profile closes the viewer under
                        // this list too.
                        dialog::close_all(window, cx);
                        crate::shell::navigate(profile(&username), window, cx);
                    }))
                    .child(avatar(&user.id, image.as_deref(), 28., cx))
                    .child(name)
            })
            .collect();
        dialog::panel(384., cx)
            .child(dialog::header(t("Tagged in clip"), None, cx))
            .child(
                div()
                    .id("mentions-list")
                    .flex()
                    .flex_col()
                    .my(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .max_h(px(600.))
                    .overflow_y_scroll()
                    .smooth_scroll(None)
                    .children(rows),
            )
    }
}
