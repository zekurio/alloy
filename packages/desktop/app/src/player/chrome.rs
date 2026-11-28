//! The player chrome (`video-player-chrome.tsx`): play, volume
//! (`video-volume-control.tsx`), the scrubber (`video-scrubber.tsx`), the
//! settings menu (`video-settings-menu.tsx`), and fullscreen, over a gradient
//! at the bottom of the video. It hides while playing once the pointer rests
//! or leaves, and stays while paused or while the settings menu is open.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PLAYBACK_RATES, VideoPlayer};
use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::menu::{Menu, MenuEntry, Popup};
use crate::ui::{RADIUS_MD, TextScale, icon};

const HIDE_DELAY: Duration = Duration::from_millis(1600);
const BUTTON: f32 = 40.;
const GLYPH: f32 = 18.;
/// The volume slider's size and the inset at both ends of its track.
const VOLUME_HEIGHT: f32 = 128.;
const VOLUME_INSET: f32 = 20.;
/// The gap between the volume button and its open slider (`0.45rem`, raised
/// by `-translate-y-1`).
const VOLUME_GAP: f32 = 11.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SettingsView {
    #[default]
    Main,
    Quality,
    Speed,
}

pub(super) struct ChromeState {
    visible: bool,
    hide: Option<Task<()>>,
    /// The settings menu holds the chrome open.
    pinned: bool,
    hovered: bool,
    settings: Popup,
    view: SettingsView,
    volume_button_hovered: bool,
    volume_slider_hovered: bool,
    volume_dragging: bool,
    scrubbing: bool,
    scrub_rail: Rc<Cell<Bounds<Pixels>>>,
    volume_rail: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for ChromeState {
    fn default() -> Self {
        Self {
            visible: true,
            hide: None,
            pinned: false,
            hovered: false,
            settings: Popup::default(),
            view: SettingsView::Main,
            volume_button_hovered: false,
            volume_slider_hovered: false,
            volume_dragging: false,
            scrubbing: false,
            scrub_rail: Rc::default(),
            volume_rail: Rc::default(),
        }
    }
}

/// `Normal`, else the rate with a multiplication sign (`playbackRateLabel`).
fn rate_label(rate: f32) -> SharedString {
    if rate == 1. {
        return t("Normal");
    }
    let value = format!("{rate:.2}");
    let value = value.trim_end_matches('0').trim_end_matches('.');
    format!("{value}×").into()
}

impl VideoPlayer {
    pub(super) fn set_chrome_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if !visible && self.chrome.pinned {
            return;
        }
        if self.chrome.visible != visible {
            self.chrome.visible = visible;
            cx.notify();
        }
    }

    pub(super) fn clear_chrome_hide(&mut self) {
        self.chrome.hide = None;
    }

    pub(super) fn schedule_chrome_hide(&mut self, cx: &mut Context<Self>) {
        if self.chrome.pinned {
            self.chrome.hide = None;
            return;
        }
        self.chrome.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_DELAY).await;
            this.update(cx, |this, cx| {
                this.chrome.hide = None;
                this.set_chrome_visible(false, cx);
            })
            .ok();
        }));
    }

    pub(super) fn on_pointer_move(&mut self, cx: &mut Context<Self>) {
        self.chrome.hovered = true;
        self.set_chrome_visible(true, cx);
        if self.playing {
            self.schedule_chrome_hide(cx);
        }
    }

    pub(super) fn on_pointer_leave(&mut self, cx: &mut Context<Self>) {
        self.chrome.hovered = false;
        self.clear_chrome_hide();
        self.set_chrome_visible(false, cx);
    }

    /// The settings trigger: opens or closes the menu (`Popup` ignores the
    /// click that just closed it from outside).
    fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.chrome.settings.toggle();
        self.settings_changed(cx);
    }

    fn dismiss_settings(&mut self, cx: &mut Context<Self>) {
        self.chrome.settings.dismiss();
        self.settings_changed(cx);
    }

    /// Closes the settings menu; false when it wasn't open.
    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.chrome.settings.is_open();
        if open {
            self.dismiss_settings(cx);
        }
        open
    }

    /// An open settings menu pins the chrome; closing it resumes what the
    /// pointer would have done: hide at once if it left the player, else
    /// count down again while playing (`setChromePinned`).
    fn settings_changed(&mut self, cx: &mut Context<Self>) {
        let open = self.chrome.settings.is_open();
        if self.chrome.pinned == open {
            return;
        }
        self.chrome.pinned = open;
        self.clear_chrome_hide();
        if open {
            self.chrome.view = SettingsView::Main;
            self.chrome.visible = true;
        } else if !self.chrome.hovered {
            self.chrome.visible = false;
        } else if self.playing {
            self.schedule_chrome_hide(cx);
        }
        cx.notify();
    }

    fn scrub_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let rail = self.chrome.scrub_rail.get();
        let duration = self.duration().unwrap_or(0.);
        if duration <= 0. || rail.size.width <= px(0.) {
            return;
        }
        let fraction = ((x - rail.origin.x) / rail.size.width).clamp(0., 1.);
        self.seek_keep_playing(f64::from(fraction) * duration, cx);
    }

    fn volume_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let rail = self.chrome.volume_rail.get();
        let track = (f32::from(rail.size.height) - VOLUME_INSET * 2.).max(1.);
        let volume = (f32::from(rail.bottom() - y) - VOLUME_INSET) / track;
        self.set_volume(volume.clamp(0., 1.), cx);
    }

    /// The bar (`ChromeBar`); nothing while hidden.
    pub(super) fn chrome_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.chrome.visible {
            return div().into_any_element();
        }
        let fade = |from: f32, to: f32, top: f32, height: f32| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(height))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(black().opacity(from), 0.),
                    linear_color_stop(black().opacity(to), 1.),
                ))
        };
        div()
            .id("video-chrome")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(88.))
            .pt(px(28.))
            .px(px(4.))
            // Clicks on the bar never reach the video beneath.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(fade(0., 0.25, 0., 44.))
            .child(fade(0.25, 0.85, 44., 44.))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(60.))
                    .min_w_0()
                    .child(self.play_button(cx))
                    .child(self.volume_control(cx))
                    .child(div().flex_1().min_w_0().px(px(8.)).child(self.scrubber(cx)))
                    .child(self.settings_menu(cx))
                    .child(chrome_button("video-fullscreen", "maximize").on_click(
                        cx.listener(|this, _, window, cx| this.toggle_fullscreen(window, cx)),
                    )),
            )
            .into_any_element()
    }

    fn play_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        chrome_button("video-play", if self.playing { "pause" } else { "play" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx)))
    }

    /// `VolumeControl`: the mute button, and the vertical slider above it
    /// while the pointer is on either or a drag runs.
    fn volume_control(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let volume = self.volume;
        let effective = if volume.muted { 0. } else { volume.volume };
        let glyph = if volume.muted || volume.volume == 0. {
            "volume-x"
        } else if volume.volume < 0.5 {
            "volume-1"
        } else {
            "volume-2"
        };
        let state = &self.chrome;
        let open =
            state.volume_button_hovered || state.volume_slider_hovered || state.volume_dragging;
        div()
            .id("video-volume")
            .relative()
            .flex()
            .items_center()
            .child(
                chrome_button("video-mute", glyph)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.chrome.volume_button_hovered = *hovered;
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let muted = this.volume.muted;
                        this.set_muted(!muted, cx);
                    })),
            )
            .when(open, |this| this.child(self.volume_slider(effective, cx)))
    }

    fn volume_slider(&self, effective: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let track = VOLUME_HEIGHT - VOLUME_INSET * 2.;
        let rail = self.chrome.volume_rail.clone();
        let dragging = self.chrome.volume_dragging;
        let player = cx.entity().downgrade();
        let accent_glow = p.accent.opacity(0.7);
        // Covers the slider and the gap down to the button, so the pointer
        // can travel between them.
        div()
            .id("video-volume-zone")
            .absolute()
            .left_0()
            .bottom(px(BUTTON))
            .w(px(BUTTON))
            .h(px(VOLUME_HEIGHT + VOLUME_GAP))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.chrome.volume_slider_hovered = *hovered;
                cx.notify();
            }))
            .child(
                div()
                    .id("video-volume-slider")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(BUTTON))
                    .h(px(VOLUME_HEIGHT))
                    .rounded_full()
                    .border_1()
                    .border_color(white().opacity(0.15))
                    .bg(hsla(220. / 360., 0.12, 0.06, 0.6))
                    .shadow(vec![BoxShadow {
                        color: black().opacity(0.72),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(54.),
                        spread_radius: px(-18.),
                        inset: false,
                    }])
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.chrome.volume_dragging = true;
                            this.volume_to(event.position.y, cx);
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(VOLUME_INSET))
                            .bottom(px(VOLUME_INSET))
                            .left(px((BUTTON - 3.) / 2. - 1.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(white().opacity(0.25)),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(VOLUME_INSET - 1.))
                            .left(px((BUTTON - 3.) / 2. - 1.))
                            .w(px(3.))
                            .h(px(effective * track))
                            .rounded_full()
                            .bg(p.accent)
                            .shadow(glow(accent_glow, 14.)),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(VOLUME_INSET - 1. + effective * track - 5.))
                            .left(px((BUTTON - 10.) / 2. - 1.))
                            .size(px(10.))
                            .rounded_full()
                            .bg(p.accent),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| rail.set(bounds),
                            move |_, _, window, _| {
                                if dragging {
                                    follow_drag(
                                        window,
                                        player,
                                        |this, position, cx| this.volume_to(position.y, cx),
                                        |this, cx| {
                                            this.chrome.volume_dragging = false;
                                            cx.notify();
                                        },
                                    );
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
    }

    /// `VideoScrubber` (translucent): track, buffered range, progress, knob.
    fn scrubber(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let duration = self.duration().unwrap_or(0.);
        let fraction = |time: f64| {
            if duration > 0. {
                (time / duration).clamp(0., 1.) as f32
            } else {
                0.
            }
        };
        let progress = fraction(self.position());
        let buffered = fraction(self.to_playback(self.cached_until));
        let rail = self.chrome.scrub_rail.clone();
        let scrubbing = self.chrome.scrubbing;
        let player = cx.entity().downgrade();
        let layer = |width: f32, color: Hsla| {
            div()
                .absolute()
                .left_0()
                .top(px(4.))
                .h(px(4.))
                .w(relative(width))
                .rounded_full()
                .bg(color)
        };
        div()
            .id("video-scrubber")
            .relative()
            .w_full()
            .h(px(12.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if duration <= 0. {
                        return;
                    }
                    this.chrome.scrubbing = true;
                    this.scrub_to(event.position.x, cx);
                }),
            )
            .child(layer(1., white().opacity(0.2)))
            .child(layer(buffered, white().opacity(0.3)))
            .child(layer(progress, p.accent).shadow(glow(p.accent_glow, 8.)))
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(relative(progress))
                    .ml(px(-5.))
                    .size(px(10.))
                    .rounded_full()
                    .bg(p.accent),
            )
            .child(
                canvas(
                    move |bounds, _, _| rail.set(bounds),
                    move |_, _, window, _| {
                        if scrubbing {
                            follow_drag(
                                window,
                                player,
                                |this, position, cx| this.scrub_to(position.x, cx),
                                |this, cx| {
                                    this.chrome.scrubbing = false;
                                    cx.notify();
                                },
                            );
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// `VideoSettingsMenu`: quality and speed, each a submenu.
    fn settings_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let open = self.chrome.settings.is_open();
        let trigger = chrome_button("video-settings", "settings")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_settings(cx)));
        div()
            .relative()
            .child(trigger)
            .when(open, |this| this.child(self.settings_panel(cx)))
    }

    fn settings_panel(&mut self, cx: &mut Context<Self>) -> Menu {
        let p = cx.palette().clone();
        let show_quality = self.qualities.len() > 1;
        let view = match self.chrome.view {
            SettingsView::Quality if show_quality => SettingsView::Quality,
            SettingsView::Quality => SettingsView::Main,
            view => view,
        };
        let player = cx.entity().downgrade();
        let menu = Menu::new("video-settings-menu", {
            let player = player.clone();
            move |_, cx| {
                player.update(cx, |this, cx| this.dismiss_settings(cx)).ok();
            }
        })
        .min_width(256.)
        .offset(8.)
        .above();
        let row = |id: &'static str, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(32.))
                .pl(px(12.))
                .pr(px(8.))
                .rounded(px(RADIUS_MD))
                .fs_sm()
                .text_color(p.foreground_muted)
                .cursor_pointer()
                .hover({
                    let bg = p.foreground.opacity(0.06);
                    move |style| style.bg(bg)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.chrome.view = match id {
                        "settings-quality" => SettingsView::Quality,
                        "settings-speed" => SettingsView::Speed,
                        _ => SettingsView::Main,
                    };
                    cx.notify();
                }))
        };
        match view {
            SettingsView::Main => {
                let quality = self
                    .quality
                    .as_ref()
                    .and_then(|id| self.qualities.iter().find(|quality| &quality.id == id))
                    .map(|quality| quality.label.clone())
                    .unwrap_or_default();
                let mut rows = Vec::new();
                if show_quality {
                    rows.push((
                        "settings-quality",
                        "sliders-horizontal",
                        t("Quality"),
                        quality,
                    ));
                }
                rows.push((
                    "settings-speed",
                    "gauge",
                    t("Playback speed"),
                    rate_label(self.speed),
                ));
                menu.entries(rows.into_iter().map(|(id, glyph, label, value)| {
                    MenuEntry::Custom(
                        row(id, cx)
                            .child(icon(glyph).size(px(16.)).text_color(p.foreground_dim))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(p.foreground)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .ml_auto()
                                    .flex_none()
                                    .pl(px(12.))
                                    .fs_xs()
                                    .text_color(p.foreground_dim)
                                    .child(value),
                            )
                            .child(
                                icon("chevron-right")
                                    .size(px(16.))
                                    .text_color(p.foreground_dim),
                            )
                            .into_any_element(),
                    )
                }))
            }
            SettingsView::Quality | SettingsView::Speed => {
                let title = if view == SettingsView::Quality {
                    t("Quality")
                } else {
                    t("Playback speed")
                };
                let back = row("settings-back", cx)
                    .text_color(p.foreground)
                    .medium()
                    .child(
                        icon("chevron-left")
                            .size(px(16.))
                            .text_color(p.foreground_dim),
                    )
                    .child(title)
                    .into_any_element();
                let choices: Vec<MenuEntry> = if view == SettingsView::Quality {
                    self.qualities
                        .iter()
                        .map(|quality| {
                            let id = quality.id.clone();
                            let player = player.clone();
                            MenuEntry::item(
                                SharedString::from(format!("quality-{}", quality.id)),
                                quality.label.clone(),
                                move |_, cx| {
                                    let id = id.clone();
                                    player
                                        .update(cx, |this, cx| this.select_quality(&id, cx))
                                        .ok();
                                },
                            )
                            .checked(self.quality.as_deref() == Some(quality.id.as_str()))
                        })
                        .collect()
                } else {
                    PLAYBACK_RATES
                        .iter()
                        .map(|&rate| {
                            let player = player.clone();
                            MenuEntry::item(
                                SharedString::from(format!("rate-{rate}")),
                                rate_label(rate),
                                move |_, cx| {
                                    player
                                        .update(cx, |this, cx| this.set_playback_rate(rate, cx))
                                        .ok();
                                },
                            )
                            .checked(self.speed == rate)
                        })
                        .collect()
                };
                menu.entry(MenuEntry::Custom(back))
                    .entry(MenuEntry::Separator)
                    .entries(choices)
            }
        }
    }
}

/// A round 40 px chrome button with a white 18 px glyph.
fn chrome_button(id: &'static str, glyph: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded_full()
        .text_color(white())
        .cursor_pointer()
        .child(icon(glyph).size(px(GLYPH)))
}

fn glow(color: Hsla, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// While a drag runs, follows the pointer anywhere in the window and ends
/// on release.
fn follow_drag(
    window: &mut Window,
    player: WeakEntity<VideoPlayer>,
    on_move: impl Fn(&mut VideoPlayer, Point<Pixels>, &mut Context<VideoPlayer>) + 'static,
    on_end: impl Fn(&mut VideoPlayer, &mut Context<VideoPlayer>) + 'static,
) {
    let move_player = player.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left) {
            move_player
                .update(cx, |this, cx| on_move(this, event.position, cx))
                .ok();
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
            player.update(cx, |this, cx| on_end(this, cx)).ok();
        }
    });
}
