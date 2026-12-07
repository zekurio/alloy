//! The upload center (`UploadCenter`, `QueueItemRow`, `QueueProgressBar`):
//! the round button at the bottom right of every page and its popover
//! listing uploads, encodes, and downloads.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::import::{self, ImportState};
use super::queue::{QueueItem, QueuePhase, QueueStatus, RowSource, UploadQueue};
use crate::app::AppState;
use crate::desktop::Desktop;
use crate::i18n::{t, tp};
use crate::router::Route;
use crate::theme::ActivePalette;
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::{
    Button, CONTENT_PADDING, HEADER_HEIGHT, RADIUS_LG, RADIUS_MD, RADIUS_SM, TextScale,
    avatar_colors, icon, icon_sized, remote_image,
};
use crate::{runtime, shell};

/// `--app-popover-anchor-inset`: the content padding plus 5px.
const POPOVER_INSET: f32 = CONTENT_PADDING + 5.;
const POPOVER_WIDTH: f32 = 420.;
/// `max-h-[28rem]` of the list.
const LIST_MAX_HEIGHT: f32 = 448.;
const FAB_SIZE: f32 = 48.;
/// How long a copied link shows its check (`useActionFeedback`).
const COPIED_FOR: Duration = Duration::from_millis(1400);

struct CenterHandle(Entity<UploadCenter>);

impl Global for CenterHandle {}

pub struct UploadCenter {
    queue: Entity<UploadQueue>,
    open: bool,
    focus: FocusHandle,
    /// The last copied link's row, until its check fades.
    copied: Option<(String, Instant)>,
    _subscriptions: [Subscription; 2],
}

impl UploadCenter {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(handle) = cx.try_global::<CenterHandle>() {
            return handle.0.clone();
        }
        let center = cx.new(Self::new);
        cx.set_global(CenterHandle(center.clone()));
        center
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let queue = UploadQueue::global(cx);
        Self {
            _subscriptions: [
                cx.observe(&queue, |_, _, cx| cx.notify()),
                cx.observe_global::<ImportState>(|_, cx| cx.notify()),
            ],
            queue,
            open: false,
            focus: cx.focus_handle(),
            copied: None,
        }
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = open;
        if open {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn open_row(&mut self, source: &RowSource, window: &mut Window, cx: &mut Context<Self>) {
        match source {
            RowSource::Server { id, .. } => {
                let Some(api) = AppState::api(cx) else { return };
                let id = id.clone();
                let request = runtime::io(async move { api.clip(&id).await });
                window
                    .spawn(cx, async move |cx| match request.await {
                        Ok(clip) => {
                            cx.update(|window, cx| {
                                crate::viewer::open(clip, Vec::new(), window, cx)
                            })
                            .ok();
                        }
                        Err(error) => log::warn!("Couldn't open the clip: {error:#}"),
                    })
                    .detach();
            }
            RowSource::Download {
                item: Some(item), ..
            } => {
                let Some(runtime) = Desktop::runtime(cx) else {
                    return;
                };
                let item = item.clone();
                let path = runtime::io(async move {
                    runtime.reveal_path(item).await.map_err(anyhow::Error::msg)
                });
                cx.spawn(async move |_, cx| match path.await {
                    Ok(path) => cx.update(|cx| cx.reveal_path(&path)),
                    Err(error) => log::warn!("Couldn't show the download: {error:#}"),
                })
                .detach();
            }
            RowSource::Download { item: None, .. } | RowSource::Local(_) => {}
        }
    }

    fn copy_link(&mut self, item: &QueueItem, cx: &mut Context<Self>) {
        let (RowSource::Server { id, game_slug }, Some(api)) = (&item.source, AppState::api(cx))
        else {
            return;
        };
        let link = super::clip_link(&api, game_slug.as_deref(), id);
        cx.write_to_clipboard(ClipboardItem::new_string(link));
        self.copied = Some((item.id.clone(), Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                if this
                    .copied
                    .as_ref()
                    .is_some_and(|(_, at)| at.elapsed() >= COPIED_FOR)
                {
                    this.copied = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_fab(
        &self,
        active: usize,
        failed_only: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.palette().clone();
        let glyph = if failed_only {
            "triangle-alert"
        } else if active > 0 {
            "cloud-upload"
        } else {
            "plus"
        };
        let hover_bg = p.accent_hover;
        let active_bg = p.accent_active;
        div()
            .id("upload-center")
            // Without this, the page under the button counts as hovered too,
            // so a click here also opens the clip card or link beneath it.
            .occlude()
            .absolute()
            .right(px(CONTENT_PADDING))
            .bottom(px(CONTENT_PADDING))
            .flex()
            .items_center()
            .justify_center()
            .size(px(FAB_SIZE))
            .rounded_full()
            .border_1()
            .border_color(p.accent)
            .bg(p.accent)
            .text_color(p.accent_foreground)
            .cursor_pointer()
            .shadow(vec![
                BoxShadow {
                    color: black().opacity(0.4),
                    offset: point(px(0.), px(10.)),
                    blur_radius: px(15.),
                    spread_radius: px(-3.),
                    inset: false,
                },
                BoxShadow {
                    color: black().opacity(0.4),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(6.),
                    spread_radius: px(-4.),
                    inset: false,
                },
            ])
            .hover(move |style| style.bg(hover_bg))
            .active(move |style| style.bg(active_bg))
            .tooltip(|window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(t("Upload center")).build(window, cx)
            })
            .child(icon(glyph).size(px(22.)))
            .when(active > 0, |this| {
                // `NumberBadge`.
                this.child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .right(px(-4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(20.))
                        .min_w(px(20.))
                        .px_1()
                        .rounded_full()
                        .border_2()
                        .border_color(p.background)
                        .bg(p.surface_raised)
                        .text_color(p.foreground)
                        .text_size(px(12.))
                        .line_height(px(12.))
                        .semibold()
                        .child(if active > 99 {
                            "99+".to_owned()
                        } else {
                            active.to_string()
                        }),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| this.set_open(true, window, cx)))
    }

    fn render_popover(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let summary = self.queue.read(cx).summary(cx);
        let count = summary.as_ref().map_or(0, |summary| summary.items.len());
        let max_height = window.viewport_size().height - px(HEADER_HEIGHT + CONTENT_PADDING * 2.);
        let pending = ImportState::pending(cx);
        div()
            .id("upload-center-popover")
            .track_focus(&self.focus)
            .occlude()
            .absolute()
            .right(px(POPOVER_INSET))
            .bottom(px(CONTENT_PADDING))
            .flex()
            .flex_col()
            .w(px(POPOVER_WIDTH))
            .max_h(max_height)
            .overflow_hidden()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .text_color(p.foreground)
            .fs_sm()
            .shadow(vec![BoxShadow {
                color: p.floating_shadow,
                offset: point(px(0.), px(30.)),
                blur_radius: px(80.),
                spread_radius: px(-32.),
                inset: false,
            }])
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.set_open(false, window, cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.set_open(false, window, cx)))
            .child(
                // `PopoverHeader`.
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .min_h(px(40.))
                    .px_3()
                    .py(px(6.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(div().fs_sm().semibold().child(t("Uploads")))
                    .child(
                        div()
                            .fs_xs()
                            .semibold()
                            .text_color(p.foreground_muted)
                            .child(if count == 0 {
                                t("empty")
                            } else {
                                tp(count as u64, "{count} item", "{count} items", &[])
                            }),
                    ),
            )
            .child(
                div()
                    .id("upload-center-list")
                    .flex_1()
                    .min_h_0()
                    .max_h(px(LIST_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .smooth_scroll(None)
                    .p_2()
                    .map(|this| match summary {
                        Some(summary) => {
                            let last = summary.items.len().saturating_sub(1);
                            this.child(div().flex().flex_col().children(
                                summary.items.into_iter().enumerate().map(|(index, item)| {
                                    self.render_row(item, index == last, cx).into_any_element()
                                }),
                            ))
                        }
                        None => this.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .px_6()
                                .py_8()
                                .child(
                                    div()
                                        .fs_sm()
                                        .medium()
                                        .text_color(p.foreground)
                                        .child(t("Nothing in the queue")),
                                )
                                .child(
                                    div()
                                        .fs_xs()
                                        .semibold()
                                        .text_color(p.foreground_muted)
                                        .child(t("New uploads and processing jobs appear here.")),
                                ),
                        ),
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_t_1()
                    .border_color(p.border)
                    .child(div().flex_1().min_w_0().child({
                        let hover_bg = p.surface_raised;
                        let hover_fg = p.foreground;
                        div()
                            .id("upload-center-library")
                            .flex()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .h(px(28.))
                            .px(px(14.))
                            .rounded(px(RADIUS_LG))
                            .fs_xs()
                            .semibold()
                            .text_color(p.foreground_muted)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                            .child(t("Open library"))
                            .child(icon_sized("arrow-right", 16., p.foreground_dim))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_open(false, window, cx);
                                shell::navigate(Route::Library, window, cx);
                            }))
                    }))
                    .child(
                        div().flex_1().min_w_0().child(
                            Button::new("upload-center-upload")
                                .primary()
                                .small()
                                .full_width()
                                .loading(pending)
                                .icon("upload")
                                .label(t("Upload"))
                                .tooltip(t("Upload media"))
                                // The desktop branch of `GlobalUploadControl`:
                                // import into the library.
                                .on_click(|_, window, cx| import::start(window, cx)),
                        ),
                    ),
            )
    }

    /// `QueueItemRow`.
    fn render_row(&self, item: QueueItem, last: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let failed = item.status == QueueStatus::Failed;
        let done = item.status.is_completed();
        let show_bar = !failed && !done && item.show_progress;
        // `queueItemTone`.
        let tone = if failed {
            p.danger
        } else if item.phase == QueuePhase::Processing {
            p.warning
        } else if done {
            p.success
        } else {
            p.accent
        };
        let hover_bg = p.surface_raised.opacity(0.6);
        let actions = item.actions;
        let copied = self.copied.as_ref().is_some_and(|(id, _)| *id == item.id);
        let source = item.source.clone();
        let mut buttons: Vec<AnyElement> = Vec::new();
        if actions.open {
            let source = source.clone();
            buttons.push(
                queue_button("open", "external-link", t("Open"), false, cx)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_row(&source, window, cx)),
                    )
                    .into_any_element(),
            );
        }
        if actions.copy_link {
            let row = item.clone();
            buttons.push(
                queue_button(
                    "copy",
                    if copied { "check" } else { "copy" },
                    if copied { t("Copied") } else { t("Copy link") },
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.copy_link(&row, cx)))
                .into_any_element(),
            );
        }
        if failed && actions.retry {
            let source = source.clone();
            let queue = self.queue.clone();
            buttons.push(
                queue_button("retry", "refresh-cw", t("Retry"), false, cx)
                    .on_click(move |_, _, cx| {
                        queue.update(cx, |queue, cx| queue.retry(&source, cx));
                    })
                    .into_any_element(),
            );
        }
        if actions.cancel && !failed && !done {
            let source = source.clone();
            let queue = self.queue.clone();
            buttons.push(
                queue_button("cancel", "x", t("Cancel"), false, cx)
                    .on_click(move |_, _, cx| {
                        queue.update(cx, |queue, cx| queue.cancel(&source, cx));
                    })
                    .into_any_element(),
            );
        }
        if actions.dismiss {
            let queue = self.queue.clone();
            buttons.push(
                queue_button("dismiss", "trash", t("Remove from queue"), true, cx)
                    .on_click(move |_, _, cx| {
                        queue.update(cx, |queue, cx| queue.dismiss(&source, cx));
                    })
                    .into_any_element(),
            );
        }
        div()
            .id(SharedString::from(format!("queue-row-{}", item.id)))
            .relative()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .py(px(10.))
            .rounded(px(RADIUS_MD))
            .when(!last, |this| this.border_b_1().border_color(p.border))
            .hover(move |style| style.bg(hover_bg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(queue_thumb(&item, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .pr_9()
                            .child(
                                div()
                                    .truncate()
                                    .fs_sm()
                                    .line_height(px(16.))
                                    .semibold()
                                    .text_color(p.foreground)
                                    .child(item.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(6.))
                                    .fs_xs()
                                    .medium()
                                    .text_color(tone)
                                    .child(div().truncate().child(item.label.clone()))
                                    .when(show_bar && !item.indeterminate, |this| {
                                        this.child(
                                            div()
                                                .flex_none()
                                                .semibold()
                                                .child(format!("{}%", item.progress.round())),
                                        )
                                    }),
                            )
                            .when(failed && !item.detail.is_empty(), |this| {
                                this.child(
                                    div()
                                        .line_clamp(2)
                                        .fs_xs()
                                        .line_height(px(16.5))
                                        .medium()
                                        .text_color(p.danger.opacity(0.9))
                                        .child(item.detail.clone()),
                                )
                            }),
                    ),
            )
            .when(show_bar, |this| {
                this.child(progress_bar(item.progress, item.indeterminate, tone, cx))
            })
            // A child of the row, which CSS positions it against. Its 1px
            // ring sits outside the box, so the border box starts 1px out.
            .when(!buttons.is_empty(), |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .p(px(2.))
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.surface_raised)
                        .shadow(vec![BoxShadow {
                            color: black().opacity(0.35),
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(12.),
                            spread_radius: px(-4.),
                            inset: false,
                        }])
                        .children(buttons),
                )
            })
    }
}

impl Render for UploadCenter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = matches!(
            shell::current_route(cx),
            Some(Route::LibraryCapture { .. } | Route::LibraryClip { .. })
        );
        if editing || AppState::api(cx).is_none() {
            return Empty.into_any_element();
        }
        let summary = self.queue.read(cx).summary(cx);
        let active = summary.as_ref().map_or(0, |summary| summary.active);
        let failed_only = summary
            .as_ref()
            .is_some_and(|summary| summary.active == 0 && summary.failed > 0);
        if self.open {
            self.render_popover(window, cx).into_any_element()
        } else {
            self.render_fab(active, failed_only, cx).into_any_element()
        }
    }
}

/// `QueueIconButton`: a 28px ghost icon button.
fn queue_button(
    id: &'static str,
    glyph: &'static str,
    label: SharedString,
    destructive: bool,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette().clone();
    let hover_fg = if destructive { p.danger } else { p.foreground };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(RADIUS_LG))
        .text_color(p.foreground_muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(hover_fg))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .child(icon(glyph).size(px(16.)))
}

/// `QueueThumb`: the poster over the row's tint and blurhash.
fn queue_thumb(item: &QueueItem, cx: &mut App) -> Div {
    let (tint, _) = avatar_colors(&item.seed);
    let url = item
        .thumb_url
        .as_deref()
        .or(item.thumb_fallback_url.as_deref());
    div()
        .relative()
        .flex_none()
        .w(px(40. * 16. / 9.))
        .h(px(40.))
        .rounded(px(RADIUS_SM))
        .overflow_hidden()
        .bg(tint.opacity(0.5))
        .child(remote_image(
            url,
            item.thumb_blurhash.as_deref(),
            ObjectFit::Contain,
            RADIUS_SM,
            cx,
        ))
}

/// `QueueProgressBar`: a 3px track, filled to `value` percent, or a sweep
/// while the progress has no number yet.
fn progress_bar(value: f32, indeterminate: bool, color: Hsla, cx: &App) -> Div {
    let track = cx.palette().foreground.opacity(0.1);
    div()
        .relative()
        .w_full()
        .h(px(3.))
        .rounded_full()
        .overflow_hidden()
        .bg(track)
        .map(|this| {
            if indeterminate {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(relative(1. / 3.))
                        .rounded_full()
                        .bg(color)
                        .with_animation(
                            "queue-indeterminate",
                            Animation::new(Duration::from_millis(1050))
                                .repeat()
                                .with_easing(ease_out_quint()),
                            |bar, delta| bar.left(relative(-0.4 + 1.8 * delta)),
                        ),
                )
            } else {
                this.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(relative(value.clamp(0., 100.) / 100.))
                        .rounded_full()
                        .bg(color),
                )
            }
        })
}
