//! The clip editor's single-range trimmer (`useTrimPlayback`, `MediaStage`,
//! `TrimTransportControls`, `TrimBar`, `TrimHandle`, `EditorVolumeControl`):
//! one kept source range, the playhead in source time, and playback that
//! loops within the range. The local capture editor and the uploaded clip
//! editor share it.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::waveform::{Waveform, waveform_canvas};
use crate::format;
use crate::i18n::t;
use crate::player::{PlayerEvent, VideoPlayer};
use crate::theme::ActivePalette;
use crate::ui::{Button, ButtonSize, RADIUS_MD, TextScale, icon};

pub const MIN_TRIM_MS: f64 = 1000.;
/// Tolerance when deciding whether the trim still covers the full clip.
const FULL_CLIP_TOLERANCE_MS: f64 = 50.;
const TRIM_DRAG_THRESHOLD_PX: f32 = 4.;
/// The bar handles' grip width, and how far past it they still catch the
/// pointer (inside the kept range only, which clips them).
const HANDLE_WIDTH: f32 = 10.;
const HANDLE_REACH: f32 = 6.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrimRange {
    pub start_ms: f64,
    pub end_ms: f64,
}

#[derive(Clone, Copy)]
enum DragMode {
    Seek,
    /// A press on a handle or the kept range that becomes a drag once it
    /// moves past the threshold, or a seek to `seek_ms` on release.
    Pending {
        target: DragTarget,
        seek_ms: f64,
        origin: Point<Pixels>,
    },
    Active(DragTarget),
}

#[derive(Clone, Copy)]
enum DragTarget {
    Start,
    End,
    /// Keeps the grabbed spot under the pointer.
    Move {
        grab_offset_ms: f64,
    },
}

/// The trim state machine (`useTrimPlayback`).
pub struct TrimPlayback {
    player: Option<Entity<VideoPlayer>>,
    playing: bool,
    duration_ms: f64,
    trim: TrimRange,
    /// Whether the trim was seeded from persisted bounds: a seeded end is a
    /// real cut point, so adopting the real duration never expands it.
    seeded: bool,
    can_trim: bool,
    current_ms: f64,
    drag: Option<DragMode>,
    bar_bounds: Bounds<Pixels>,
    focus_start: FocusHandle,
    focus_end: FocusHandle,
    focus_move: FocusHandle,
    /// Follows the player every frame while it plays.
    ticker: Option<Task<()>>,
    _player: Option<Subscription>,
}

impl TrimPlayback {
    pub fn new(
        initial_duration_ms: f64,
        initial_trim: Option<TrimRange>,
        can_trim: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let trim = match initial_trim {
            Some(trim) => TrimRange {
                start_ms: trim
                    .start_ms
                    .max(0.)
                    .min((initial_duration_ms - MIN_TRIM_MS).max(0.)),
                end_ms: trim
                    .end_ms
                    .min(initial_duration_ms)
                    .max(initial_duration_ms.min(trim.start_ms + MIN_TRIM_MS)),
            },
            None => TrimRange {
                start_ms: 0.,
                end_ms: initial_duration_ms,
            },
        };
        Self {
            player: None,
            playing: false,
            duration_ms: initial_duration_ms,
            current_ms: trim.start_ms,
            trim,
            seeded: initial_trim.is_some(),
            can_trim,
            drag: None,
            bar_bounds: Bounds::default(),
            focus_start: cx.focus_handle(),
            focus_end: cx.focus_handle(),
            focus_move: cx.focus_handle(),
            ticker: None,
            _player: None,
        }
    }

    /// Drives `player`, following its time, play state, and end.
    pub fn attach(&mut self, player: &Entity<VideoPlayer>, cx: &mut Context<Self>) {
        self._player = Some(cx.subscribe(player, |this, _, event, cx| match event {
            PlayerEvent::Loaded { .. } | PlayerEvent::TimeUpdate(_) => this.adopt_duration(cx),
            PlayerEvent::PlayingChanged(playing) => {
                this.playing = *playing;
                this.sync_ticker(cx);
                cx.notify();
            }
            PlayerEvent::Ended => this.handle_ended(cx),
            PlayerEvent::VideoClick => this.toggle_playback(cx),
            _ => {}
        }));
        self.player = Some(player.clone());
    }

    pub fn set_can_trim(&mut self, can_trim: bool) {
        self.can_trim = can_trim;
    }

    pub fn duration_ms(&self) -> f64 {
        self.duration_ms
    }

    pub fn trim(&self) -> TrimRange {
        self.trim
    }

    pub fn current_ms(&self) -> f64 {
        self.current_ms
    }

    pub fn range_ms(&self) -> f64 {
        (self.trim.end_ms - self.trim.start_ms).max(0.)
    }

    pub fn trimmed(&self) -> bool {
        self.duration_ms > 0.
            && (self.trim.start_ms > FULL_CLIP_TOLERANCE_MS
                || self.trim.end_ms < self.duration_ms - FULL_CLIP_TOLERANCE_MS)
    }

    /// The persisted form: None for the full clip (`toPersistedTrimRange`).
    pub fn persisted(&self) -> Option<(u64, u64)> {
        self.trimmed().then(|| {
            (
                self.trim.start_ms.round() as u64,
                self.trim.end_ms.round() as u64,
            )
        })
    }

    pub fn set_trim(&mut self, trim: TrimRange, cx: &mut Context<Self>) {
        self.trim = trim;
        cx.notify();
    }

    pub fn set_current_ms(&mut self, ms: f64, cx: &mut Context<Self>) {
        self.current_ms = ms;
        cx.notify();
    }

    fn with_player(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut VideoPlayer, &mut Context<VideoPlayer>),
    ) {
        if let Some(player) = self.player.clone() {
            player.update(cx, f);
        }
    }

    fn player_ms(&self, cx: &App) -> Option<f64> {
        self.player
            .as_ref()
            .map(|player| player.read(cx).position() * 1000.)
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.with_player(cx, |player, cx| player.pause(cx));
    }

    fn sync_ticker(&mut self, cx: &mut Context<Self>) {
        if !self.playing {
            self.ticker = None;
        } else if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    if this.update(cx, |this, cx| this.follow_player(cx)).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Loops back to the trim start once playback runs past the trim end.
    fn follow_player(&mut self, cx: &mut Context<Self>) {
        let Some(source_ms) = self.player_ms(cx) else {
            return;
        };
        let TrimRange { start_ms, end_ms } = self.trim;
        if end_ms > start_ms && source_ms >= end_ms - 10. {
            self.with_player(cx, |player, cx| player.seek(start_ms / 1000., cx));
            self.current_ms = start_ms;
        } else {
            self.current_ms = source_ms;
        }
        cx.notify();
    }

    /// Adopts the duration the player reports and fits the trim into it.
    fn adopt_duration(&mut self, cx: &mut Context<Self>) {
        let reported = self
            .player
            .as_ref()
            .and_then(|player| player.read(cx).duration())
            .map(|seconds| (seconds * 1000.).round())
            .unwrap_or(0.);
        if reported <= 0. || reported == self.duration_ms {
            return;
        }
        // An untouched full range adopts the new duration; a seeded trim
        // keeps its end and only clamps into the real media.
        let untouched = self.trim.end_ms <= 0.
            || (!self.seeded && self.trim.end_ms >= self.duration_ms - FULL_CLIP_TOLERANCE_MS);
        self.trim = TrimRange {
            start_ms: self.trim.start_ms.min((reported - MIN_TRIM_MS).max(0.)),
            end_ms: if untouched {
                reported
            } else {
                self.trim.end_ms.min(reported)
            },
        };
        self.duration_ms = reported;
        cx.notify();
    }

    pub fn seek(&mut self, source_ms: f64, cx: &mut Context<Self>) {
        let limit = if self.duration_ms > 0. {
            self.duration_ms
        } else {
            source_ms
        };
        let clamped = source_ms.max(0.).min(limit);
        self.current_ms = clamped;
        self.with_player(cx, |player, cx| player.seek(clamped / 1000., cx));
        cx.notify();
    }

    pub fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let Some(player_ms) = self.player_ms(cx) else {
            return;
        };
        if self.playing {
            return self.pause(cx);
        }
        // Restart once the range has fully played, and pull a playhead
        // parked before the range into it.
        let mut target = self.current_ms;
        if target >= self.trim.end_ms - 10. || target < self.trim.start_ms {
            target = self.trim.start_ms;
            self.current_ms = target;
        }
        let seek = (player_ms - target).abs() > 80.;
        self.with_player(cx, |player, cx| {
            if seek {
                player.seek(target / 1000., cx);
            }
            player.play(cx);
        });
        cx.notify();
    }

    pub fn stop_playback(&mut self, cx: &mut Context<Self>) {
        let start = self.trim.start_ms;
        self.pause(cx);
        self.seek(start, cx);
    }

    fn handle_ended(&mut self, cx: &mut Context<Self>) {
        self.seek(self.trim.start_ms, cx);
        self.with_player(cx, |player, cx| player.play(cx));
    }

    /// Edges follow the pointer live while the paused player scrubs to the
    /// cut frame.
    fn scrub_to(&mut self, ms: f64, cx: &mut Context<Self>) {
        self.pause(cx);
        self.current_ms = ms;
        self.with_player(cx, |player, cx| player.seek(ms / 1000., cx));
        cx.notify();
    }

    pub fn set_start(&mut self, source_ms: f64, cx: &mut Context<Self>) {
        if !self.can_trim {
            return;
        }
        let clamped = source_ms
            .min(self.trim.end_ms - MIN_TRIM_MS)
            .max(0.)
            .round();
        self.trim.start_ms = clamped;
        self.scrub_to(clamped, cx);
    }

    pub fn set_end(&mut self, source_ms: f64, cx: &mut Context<Self>) {
        if !self.can_trim {
            return;
        }
        let clamped = source_ms
            .min(self.duration_ms)
            .max(self.trim.start_ms + MIN_TRIM_MS)
            .round();
        self.trim.end_ms = clamped;
        self.scrub_to(clamped, cx);
    }

    /// Slides the whole kept range, keeping its length.
    pub fn move_to(&mut self, source_start_ms: f64, cx: &mut Context<Self>) {
        let length = self.trim.end_ms - self.trim.start_ms;
        if !self.can_trim || length <= 0. {
            return;
        }
        let max_start = (self.duration_ms - length).max(0.);
        let clamped = source_start_ms.max(0.).min(max_start).round();
        self.trim = TrimRange {
            start_ms: clamped,
            end_ms: clamped + length,
        };
        self.scrub_to(clamped, cx);
    }

    pub fn reset_trim(&mut self, cx: &mut Context<Self>) {
        self.set_trim(
            TrimRange {
                start_ms: 0.,
                end_ms: self.duration_ms,
            },
            cx,
        );
    }

    fn ms_at(&self, x: Pixels) -> f64 {
        let width = f32::from(self.bar_bounds.size.width).max(1.);
        let fraction = (f32::from(x - self.bar_bounds.origin.x) / width).clamp(0., 1.);
        fraction as f64 * self.duration_ms
    }

    fn pointer_down(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.duration_ms <= 0. {
            return;
        }
        let width = f32::from(self.bar_bounds.size.width);
        let x = f32::from(position.x - self.bar_bounds.origin.x);
        let start_x = (self.trim.start_ms / self.duration_ms) as f32 * width;
        let end_x = (self.trim.end_ms / self.duration_ms) as f32 * width;
        let grip = HANDLE_WIDTH + HANDLE_REACH;
        let pending = |target, seek_ms| DragMode::Pending {
            target,
            seek_ms,
            origin: position,
        };
        // The end handle sits over the start handle where they overlap.
        let mode = if x >= end_x - grip && x <= end_x {
            self.focus_end.focus(window, cx);
            pending(DragTarget::End, self.trim.end_ms)
        } else if x >= start_x && x <= start_x + grip {
            self.focus_start.focus(window, cx);
            pending(DragTarget::Start, self.trim.start_ms)
        } else if x >= start_x && x <= end_x {
            self.focus_move.focus(window, cx);
            let at = self.ms_at(position.x);
            pending(
                DragTarget::Move {
                    grab_offset_ms: at - self.trim.start_ms,
                },
                at,
            )
        } else {
            DragMode::Seek
        };
        self.drag = Some(mode);
        // Seeks apply at once; handle and move drags wait for movement so
        // grabbing never nudges the range.
        if matches!(mode, DragMode::Seek) {
            self.apply_drag(mode, position, cx);
        }
        cx.notify();
    }

    fn apply_drag(&mut self, mode: DragMode, position: Point<Pixels>, cx: &mut Context<Self>) {
        let at = self.ms_at(position.x);
        match mode {
            DragMode::Seek => {
                self.pause(cx);
                self.seek(at, cx);
            }
            DragMode::Pending { target, origin, .. } => {
                let distance =
                    f32::from(position.x - origin.x).hypot(f32::from(position.y - origin.y));
                if distance >= TRIM_DRAG_THRESHOLD_PX {
                    self.drag = Some(DragMode::Active(target));
                    self.apply_drag(DragMode::Active(target), position, cx);
                }
            }
            DragMode::Active(DragTarget::Start) => self.set_start(at, cx),
            DragMode::Active(DragTarget::End) => self.set_end(at, cx),
            DragMode::Active(DragTarget::Move { grab_offset_ms }) => {
                self.move_to(at - grab_offset_ms, cx)
            }
        }
    }

    fn pointer_up(&mut self, cx: &mut Context<Self>) {
        if let Some(DragMode::Pending { seek_ms, .. }) = self.drag.take() {
            self.pause(cx);
            self.seek(seek_ms, cx);
        }
        cx.notify();
    }

    /// Arrow keys nudge an edge or the range by 100ms, or a second with
    /// Shift (`trimNudgeMs`).
    fn nudge(&mut self, target: DragTarget, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.duration_ms <= 0. {
            return false;
        }
        let step = if event.keystroke.modifiers.shift {
            1000.
        } else {
            100.
        };
        let delta = match event.keystroke.key.as_str() {
            "left" => -step,
            "right" => step,
            _ => return false,
        };
        match target {
            DragTarget::Start => self.set_start(self.trim.start_ms + delta, cx),
            DragTarget::End => self.set_end(self.trim.end_ms + delta, cx),
            DragTarget::Move { .. } => self.move_to(self.trim.start_ms + delta, cx),
        }
        true
    }
}

/// The frame the media sits in (`MediaStage`): it fills the column's free
/// height, keeping `aspect_ratio`, and holds the overlays.
pub fn media_stage(aspect_ratio: f32, children: Vec<AnyElement>) -> Div {
    let ratio = if aspect_ratio.is_finite() && aspect_ratio > 0. {
        aspect_ratio
    } else {
        16. / 9.
    };
    div()
        .relative()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_MD))
        .child(
            div()
                .relative()
                .h_full()
                .max_w_full()
                .aspect_ratio(ratio)
                .children(children),
        )
}

/// `mediaAspectRatio`.
pub fn media_aspect_ratio(width: Option<u32>, height: Option<u32>) -> f32 {
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => width as f32 / height as f32,
        _ => 16. / 9.,
    }
}

/// Play, stop, and reset, then the time readout (`TrimTransportControls`).
pub fn transport_controls(
    playback: &Entity<TrimPlayback>,
    trailing: Vec<AnyElement>,
    cx: &App,
) -> Div {
    let p = cx.palette().clone();
    let state = playback.read(cx);
    let (playing, trimmed, trim) = (state.playing, state.trimmed(), state.trim);
    let range_ms = state.range_ms();
    let elapsed = (state.current_ms - trim.start_ms).max(0.).min(range_ms);
    let action = |f: fn(&mut TrimPlayback, &mut Context<TrimPlayback>)| {
        let playback = playback.downgrade();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            playback.update(cx, f).ok();
        }
    };
    let play_label = if playing {
        t("Pause (Space)")
    } else {
        t("Play (Space)")
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    Button::new("trim-play")
                        .secondary()
                        .size(ButtonSize::IconSm)
                        .icon(if playing { "pause" } else { "play" })
                        .tooltip(play_label)
                        .on_click(action(TrimPlayback::toggle_playback)),
                )
                .child(
                    Button::new("trim-stop")
                        .ghost()
                        .size(ButtonSize::IconSm)
                        .icon("square")
                        .tooltip(t("Stop"))
                        .on_click(action(TrimPlayback::stop_playback)),
                )
                .child(
                    Button::new("trim-reset")
                        .ghost()
                        .size(ButtonSize::IconSm)
                        .icon("rotate-ccw")
                        .tooltip(t("Reset trim"))
                        .disabled(!trimmed)
                        .on_click(action(TrimPlayback::reset_trim)),
                ),
        )
        .child(
            div()
                .mono()
                .fs_sm()
                .text_color(p.foreground_muted)
                .child(format!(
                    "{} / {}",
                    format::trim_ms(elapsed as u64),
                    format::trim_ms(range_ms as u64)
                )),
        )
        .when(trimmed, |this| {
            this.child(
                div()
                    .mono()
                    .fs_sm()
                    .text_color(p.foreground_faint)
                    .child(format!(
                        "{} {} – {}",
                        t("Trimmed to"),
                        format::trim_ms(trim.start_ms as u64),
                        format::trim_ms(trim.end_ms as u64)
                    )),
            )
        })
        .when(!trailing.is_empty(), |this| {
            this.child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(trailing),
            )
        })
}

/// The waveform strip with the kept range as a selected block (`TrimBar`):
/// drag the block to slide the range, an edge to resize it, or anywhere
/// else to scrub. Material outside the range stays visible, dimmed.
pub fn trim_bar(playback: &Entity<TrimPlayback>, waveform: &Waveform, cx: &App) -> Stateful<Div> {
    let p = cx.palette().clone();
    let state = playback.read(cx);
    let duration = state.duration_ms;
    let ready = duration > 0.;
    let dragging = state.drag.is_some();
    let TrimRange { start_ms, end_ms } = state.trim;
    let (start, end) = if ready {
        ((start_ms / duration) as f32, (end_ms / duration) as f32)
    } else {
        (0., 1.)
    };
    let playhead = ready.then(|| (state.current_ms / duration).clamp(0., 1.) as f32);
    let dim = p.surface_sunken.opacity(0.65);
    let nudge = |target: DragTarget| {
        let playback = playback.downgrade();
        move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
            let handled = playback
                .update(cx, |playback, cx| playback.nudge(target, event, cx))
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        }
    };
    let handle = |id: &'static str, focus: &FocusHandle, target: DragTarget, at_start: bool| {
        div()
            .id(id)
            .track_focus(focus)
            .on_key_down(nudge(target))
            .absolute()
            .top_0()
            .bottom_0()
            .map(|this| {
                if at_start {
                    this.left_0().rounded_l(px(RADIUS_MD))
                } else {
                    this.right_0().rounded_r(px(RADIUS_MD))
                }
            })
            .w(px(HANDLE_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            .bg(p.accent)
            .cursor_ew_resize()
            .child(
                div()
                    .w(px(2.))
                    .h(px(20.))
                    .rounded_full()
                    .bg(p.accent_foreground.opacity(0.8)),
            )
    };
    let down = playback.downgrade();
    let bounds_target = playback.downgrade();
    let drag_target = playback.downgrade();
    div()
        .id("trim-bar")
        .relative()
        .h(px(80.))
        .w_full()
        .when(ready, |this| {
            if dragging {
                this.cursor_grabbing()
            } else {
                this.cursor_pointer()
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            down.update(cx, |playback, cx| {
                playback.pointer_down(event.position, window, cx)
            })
            .ok();
        })
        .child(
            canvas(
                move |bounds, _, cx| {
                    bounds_target
                        .update(cx, |playback, _| playback.bar_bounds = bounds)
                        .ok();
                },
                move |_, _, window, _| {
                    if !dragging {
                        return;
                    }
                    // While dragging, follow the pointer anywhere in the
                    // window and finish on release.
                    let target = drag_target.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        target
                            .update(cx, |playback, cx| {
                                if let Some(mode) = playback.drag {
                                    playback.apply_drag(mode, event.position, cx);
                                }
                            })
                            .ok();
                    });
                    let target = drag_target.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            target
                                .update(cx, |playback, cx| playback.pointer_up(cx))
                                .ok();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(16.))
                .bottom_0()
                .overflow_hidden()
                .rounded(px(RADIUS_MD))
                .bg(p.surface_raised)
                .child(waveform_canvas(waveform, cx))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(relative(start))
                        .bg(dim),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(relative((1. - end).max(0.)))
                        .bg(dim),
                ),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(start))
                .w(relative((end - start).max(0.)))
                .overflow_hidden()
                .rounded(px(RADIUS_MD))
                .border_2()
                .border_color(p.accent)
                .map(|this| {
                    if dragging {
                        this.cursor_grabbing()
                    } else {
                        this.cursor_grab()
                    }
                })
                .child(
                    div()
                        .id("trim-move")
                        .track_focus(&state.focus_move)
                        .on_key_down(nudge(DragTarget::Move { grab_offset_ms: 0. }))
                        .flex()
                        .items_center()
                        .gap_1()
                        .h(px(16.))
                        .px_4()
                        .bg(p.accent)
                        .text_color(p.accent_foreground)
                        .text_size(px(10.))
                        .line_height(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(div().truncate().child(t("Trim selection")))
                        .child(
                            div()
                                .ml_auto()
                                .flex_none()
                                .opacity(0.8)
                                .child(format::trim_ms((end_ms - start_ms).max(0.) as u64)),
                        ),
                )
                .child(handle(
                    "trim-start",
                    &state.focus_start,
                    DragTarget::Start,
                    true,
                ))
                .child(handle("trim-end", &state.focus_end, DragTarget::End, false)),
        )
        .when_some(playhead, |this, at| {
            let shadow = vec![BoxShadow {
                color: black().opacity(0.6),
                offset: point(px(0.), px(0.)),
                blur_radius: px(4.),
                spread_radius: px(0.),
                inset: false,
            }];
            this.child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .bottom(px(-4.))
                    .left(relative(at))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(-1.))
                            .w(px(2.))
                            .rounded_full()
                            .bg(p.foreground)
                            .shadow(shadow.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .left(px(-5.))
                            .size(px(10.))
                            .rounded_full()
                            .bg(p.foreground)
                            .shadow(shadow),
                    ),
            )
        })
}

#[derive(Default)]
struct VolumeDrag {
    dragging: bool,
    rail: Bounds<Pixels>,
}

/// The trim editor's volume control (`EditorVolumeControl`): a mute button
/// with a vertical slider that opens above it on hover.
#[derive(IntoElement)]
pub struct VolumeControl {
    player: Entity<VideoPlayer>,
}

impl VolumeControl {
    pub fn new(player: Entity<VideoPlayer>) -> Self {
        Self { player }
    }
}

/// The rail's padding above and below the track.
const VOLUME_INSET: f32 = 20.;

fn volume_at(y: Pixels, rail: Bounds<Pixels>) -> f32 {
    let track = (f32::from(rail.size.height) - VOLUME_INSET * 2.).max(1.);
    (f32::from(rail.bottom() - y) - VOLUME_INSET) / track
}

impl RenderOnce for VolumeControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let state = window.use_keyed_state("editor-volume", cx, |_, _| VolumeDrag::default());
        let player = self.player.read(cx);
        let (muted, volume) = (player.muted(), player.volume());
        let effective = if muted { 0. } else { volume };
        let glyph = if muted || volume == 0. {
            "volume-x"
        } else if volume < 0.5 {
            "volume-1"
        } else {
            "volume-2"
        };
        let dragging = state.read(cx).dragging;
        let set_volume = {
            let player = self.player.downgrade();
            move |value: f32, cx: &mut App| {
                player
                    .update(cx, |player, cx| {
                        player.set_volume(value.clamp(0., 1.), cx);
                        player.set_muted(false, cx);
                    })
                    .ok();
            }
        };
        let toggle = self.player.downgrade();
        div()
            .id("editor-volume")
            .group("editor-volume")
            .relative()
            .flex()
            .items_center()
            .child(
                div()
                    .id("editor-volume-mute")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(RADIUS_MD))
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .child(icon(glyph).size(px(16.)))
                    .on_click(move |_, _, cx| {
                        toggle
                            .update(cx, |player, cx| {
                                let muted = !player.muted();
                                player.set_muted(muted, cx);
                            })
                            .ok();
                    }),
            )
            .child(
                div()
                    .id("editor-volume-rail")
                    .absolute()
                    .bottom(px(39.))
                    .left(px(-4.))
                    .h(px(128.))
                    .w(px(40.))
                    .rounded_full()
                    .border_1()
                    .border_color(white().opacity(0.15))
                    .bg(hsla(220. / 360., 0.1, 0.06, 0.6))
                    .cursor_pointer()
                    .map(|this| {
                        if dragging {
                            this.visible()
                        } else {
                            this.invisible()
                                .group_hover("editor-volume", |style| style.visible())
                        }
                    })
                    .on_mouse_down(MouseButton::Left, {
                        let state = state.clone();
                        let set_volume = set_volume.clone();
                        move |event, _, cx| {
                            cx.stop_propagation();
                            let rail = state.read(cx).rail;
                            state.update(cx, |state, cx| {
                                state.dragging = true;
                                cx.notify();
                            });
                            set_volume(volume_at(event.position.y, rail), cx);
                        }
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(VOLUME_INSET))
                            .bottom(px(VOLUME_INSET))
                            .left(px(18.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(white().opacity(0.25))
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .w_full()
                                    .h(relative(effective))
                                    .rounded_full()
                                    .bg(p.accent),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom(relative(effective))
                                    .left(px(-3.5))
                                    .mb(px(-5.))
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(p.accent),
                            ),
                    )
                    .child(
                        canvas(
                            {
                                let state = state.clone();
                                move |bounds, _, cx| {
                                    state.update(cx, |state, _| state.rail = bounds)
                                }
                            },
                            move |_, _, window, _| {
                                if !dragging {
                                    return;
                                }
                                let move_state = state.clone();
                                window.on_mouse_event(
                                    move |event: &MouseMoveEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble
                                            && move_state.read(cx).dragging
                                        {
                                            let rail = move_state.read(cx).rail;
                                            set_volume(volume_at(event.position.y, rail), cx);
                                        }
                                    },
                                );
                                let up_state = state.clone();
                                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Bubble {
                                        up_state.update(cx, |state, cx| {
                                            state.dragging = false;
                                            cx.notify();
                                        });
                                    }
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
    }
}
