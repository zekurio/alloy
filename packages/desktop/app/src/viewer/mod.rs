//! The clip viewer (`ClipViewerDialog`): a modal over the current page with
//! the clip's media on the left and its details and recommendations on the
//! right. The arrows, or Left and Right, page through the list it was opened
//! from.

mod details;
mod media;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::Clip;
use crate::app::AppState;
use crate::player::VideoPlayer;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};

/// The margins around the modal, the gutters its arrows sit in, and the
/// details column (`--clip-modal-*`).
const MARGIN: f32 = 24.;
const NAV_GUTTER: f32 = 56.;
const SIDEBAR: f32 = 360.;
const RADIUS: f32 = 12.;

/// The last clip deleted from the viewer, so the page behind it can drop it.
pub struct ClipDeleted(pub String);

impl Global for ClipDeleted {}

/// Opens `clip`, paging through `list`.
pub fn open(clip: Clip, list: Vec<Clip>, window: &mut Window, cx: &mut App) {
    let viewer = cx.new(|cx| ClipViewer::new(clip, list, window, cx));
    let column = cx.new(|cx| DetailsColumn::new(&viewer, cx));
    viewer.update(cx, |viewer, _| viewer.details_column = Some(column));
    dialog::open(viewer.clone(), window, cx);
    // The modal layer focuses itself; keys go to the viewer instead.
    viewer.read(cx).focus.clone().focus(window, cx);
}

pub struct ClipViewer {
    clip: Clip,
    list: Vec<Clip>,
    focus: FocusHandle,
    player: Option<Entity<VideoPlayer>>,
    player_events: Vec<Subscription>,
    /// The media identity the player was last given.
    media_key: Option<String>,
    /// A view was recorded for this clip.
    viewed: bool,
    details: details::Details,
    details_column: Option<Entity<DetailsColumn>>,
    /// Bumped per clip, so a stale fetch never lands on a newer clip.
    generation: u64,
    _subscriptions: Vec<Subscription>,
}

impl ClipViewer {
    fn new(clip: Clip, list: Vec<Clip>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut viewer = Self {
            clip,
            list,
            focus: cx.focus_handle(),
            player: None,
            player_events: Vec::new(),
            media_key: None,
            viewed: false,
            details: details::Details::default(),
            details_column: None,
            generation: 0,
            _subscriptions: vec![details::observe_downloads(cx)],
        };
        viewer.load(window, cx);
        viewer
    }

    /// Shows `clip`; `list` replaces the paging list when the clip came from
    /// another one (the recommendations).
    fn show(
        &mut self,
        clip: Clip,
        list: Option<Vec<Clip>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(list) = list {
            self.list = list;
        }
        self.clip = clip;
        self.viewed = false;
        self.details = details::Details::default();
        self.load(window, cx);
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Plays the clip, then refreshes it and loads what the panel shows.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        self.sync_media(window, cx);
        self.load_recommendations(cx);
        self.load_downloads(cx);
        let Some(api) = AppState::api(cx) else { return };
        let generation = self.generation;
        let id = self.clip.id.clone();
        let task = runtime::io(async move { api.clip(&id).await });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(clip) = task.await else { return };
            this.update_in(cx, |this, window, cx| {
                if this.generation == generation {
                    this.clip = clip;
                    this.sync_media(window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn neighbour(&self, offset: isize) -> Option<&Clip> {
        let index = self.list.iter().position(|clip| clip.id == self.clip.id)?;
        self.list.get(index.checked_add_signed(offset)?)
    }

    fn page(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(clip) = self.neighbour(offset).cloned() {
            self.show(clip, None, window, cx);
        }
    }

    fn record_view(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.viewed, true) {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        let id = self.clip.id.clone();
        runtime::detach(async move {
            if let Err(error) = api.record_view(&id).await {
                log::debug!("Could not record a view: {error:#}");
            }
        });
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dialog::close(cx.entity_id(), window, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let plain = !keystroke.modifiers.modified();
        let offset = match keystroke.key.as_str() {
            // An open more menu closes before the viewer does.
            "escape" if self.details.more_open() => {
                cx.stop_propagation();
                self.details.close_more();
                cx.notify();
                return;
            }
            "left" if plain => -1,
            "right" if plain => 1,
            _ => {
                // The viewer's player takes the shortcuts wherever focus is
                // in the viewer (`useActiveVideoPlayer`).
                let handled = self.player.clone().is_some_and(|player| {
                    player.update(cx, |player, cx| player.handle_key(keystroke, window, cx))
                });
                if handled {
                    cx.stop_propagation();
                }
                return;
            }
        };
        if self.neighbour(offset).is_some() {
            cx.stop_propagation();
            self.page(offset, window, cx);
        }
    }

    /// The modal's size (`DialogViewportContent`'s `lg:` sizes): the media
    /// fits beside the details column within the margins and arrow gutters.
    fn size(&self, viewport: Size<Pixels>) -> (f32, f32, f32) {
        let ratio = if self.clip.is_image() {
            self.clip.aspect_ratio()
        } else {
            16. / 9.
        };
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let room_width = width - MARGIN * 2. - NAV_GUTTER * 2. - SIDEBAR;
        let room_height = height - MARGIN * 2.;
        let media_height = room_height.min(room_width / ratio);
        let panel_height = media_height.max(480f32.min(room_height));
        let max_width = width - MARGIN * 2. - NAV_GUTTER * 2.;
        let mut panel_width = (room_width.min(room_height * ratio) + SIDEBAR).min(max_width);
        if self.clip.is_image() {
            panel_width = panel_width.max(840f32.min(max_width));
        }
        (panel_width, panel_height, media_height)
    }

    /// A chevron in the gutter beside the modal (`Previous clip` / `Next clip`).
    fn arrow(&self, offset: isize, cx: &mut Context<Self>) -> Stateful<Div> {
        let enabled = self.neighbour(offset).is_some();
        div()
            .id(if offset < 0 {
                "viewer-prev"
            } else {
                "viewer-next"
            })
            .absolute()
            .top(relative(0.5))
            .mt(px(-24.))
            .map(|this| {
                if offset < 0 {
                    this.left(px(MARGIN))
                } else {
                    this.right(px(MARGIN))
                }
            })
            .flex()
            .items_center()
            .justify_center()
            .size(px(48.))
            .text_color(white().opacity(if enabled { 0.7 } else { 0.25 }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(enabled, |this| {
                this.cursor_pointer()
                    .hover(|style| style.text_color(white()))
                    .on_click(cx.listener(move |this, _, window, cx| this.page(offset, window, cx)))
            })
            .child(
                crate::ui::icon(if offset < 0 {
                    "chevron-left"
                } else {
                    "chevron-right"
                })
                .size(px(32.)),
            )
    }
}

impl ModalView for ClipViewer {}

impl Render for ClipViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (width, height, media_height) = self.size(window.viewport_size());
        let media = self.media(media_height, cx);
        div()
            .id("clip-viewer")
            .key_context("ClipViewer")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("clip-viewer-panel")
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .flex()
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .text_color(p.foreground)
                    .shadow(dialog::floating_shadow(cx))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded_tl(px(RADIUS))
                            .rounded_bl(px(RADIUS))
                            .bg(black())
                            .child(media),
                    )
                    .children(self.details_column.clone().map(|column| {
                        column.cached(
                            StyleRefinement::default()
                                .flex_none()
                                .w(px(SIDEBAR))
                                .h_full(),
                        )
                    })),
            )
            .child(self.arrow(-1, cx))
            .child(self.arrow(1, cx))
    }
}

/// The details column as a view of its own, drawn from the cache while only
/// the video changes. Each frame notifies the player, which dirties the
/// viewer above it but not this sibling; it renders again when the viewer
/// itself notifies.
struct DetailsColumn {
    viewer: WeakEntity<ClipViewer>,
    _viewer_changed: Subscription,
}

impl DetailsColumn {
    fn new(viewer: &Entity<ClipViewer>, cx: &mut Context<Self>) -> Self {
        Self {
            viewer: viewer.downgrade(),
            _viewer_changed: cx.observe(viewer, |_, _, cx| cx.notify()),
        }
    }
}

impl Render for DetailsColumn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        self.viewer
            .update(cx, |viewer, cx| {
                let (_, height, _) = viewer.size(viewport);
                viewer.details_panel(height, window, cx).into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}
