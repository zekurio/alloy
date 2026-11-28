//! Recording status in the rail (`DesktopRecordingStatus`): an icon with a
//! status dot whose popover turns capture on or off, picks the audio sources
//! and the capture target, and opens the capture settings.

mod display_picker;
mod state;

use alloy_recorder::types::{RecordingAudioDeviceKind, RecordingCaptureMode};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use self::state::{AudioDevice, Indicator, Snapshot, audio_devices_label, toggle_audio_device};
use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::settings::{self, Section};
use crate::theme::ActivePalette;
use crate::ui::controls::Switch;
use crate::ui::menu::{Menu, MenuAlign, MenuEntry, Popup};
use crate::ui::toast;
use crate::ui::{
    Button, CONTENT_PADDING, RADIUS_LG, RADIUS_MD, RADIUS_SM, RAIL_WIDTH, TextScale, icon,
    icon_sized,
};

/// The popover's width (`w-[26rem]`).
const POPOVER_WIDTH: f32 = 416.;
/// The audio source menu's width (`w-64`).
const AUDIO_MENU_WIDTH: f32 = 256.;

/// The rail's bottom slot. The widget keeps its popover state for as long as
/// the rail shows it.
pub fn recording_status(_cx: &mut App) -> impl IntoElement {
    RecordingSlot
}

#[derive(IntoElement)]
struct RecordingSlot;

impl RenderOnce for RecordingSlot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        window.use_keyed_state("desktop-recording-status", cx, |_, cx| RecordingStatus {
            popover: Popup::default(),
            output_menu: Popup::default(),
            input_menu: Popup::default(),
            focus: cx.focus_handle(),
            load_error_shown: false,
        })
    }
}

struct RecordingStatus {
    popover: Popup,
    output_menu: Popup,
    input_menu: Popup,
    focus: FocusHandle,
    load_error_shown: bool,
}

impl RecordingStatus {
    /// The runtime never reported settings, so the widget stays loading; say
    /// why once (`toastLoadError`).
    fn toast_load_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.load_error_shown {
            return;
        }
        let Some(error) = cx.global::<Desktop>().error.clone() else {
            return;
        };
        self.load_error_shown = true;
        window.defer(cx, move |_, cx| {
            let message =
                state::error_message(&anyhow::anyhow!(error), "Couldn't load recording settings.");
            toast::error(message, cx);
        });
    }

    fn menu_mut(&mut self, kind: &RecordingAudioDeviceKind) -> &mut Popup {
        match kind {
            RecordingAudioDeviceKind::Output => &mut self.output_menu,
            RecordingAudioDeviceKind::Input => &mut self.input_menu,
        }
    }

    fn close_popover(&mut self, cx: &mut Context<Self>) {
        self.popover.dismiss();
        self.output_menu.dismiss();
        self.input_menu.dismiss();
        cx.notify();
    }

    /// Icon only; the label is in the tooltip. A gamepad would read as the
    /// Games item, so idle capture shows a broadcast glyph and only a
    /// captured game shows its icon.
    fn trigger(&self, snapshot: &Snapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let label = tf("Capture status: {label}", &[("label", &snapshot.label())]);
        let glyph = match snapshot.active_game().filter(|_| !snapshot.display_mode()) {
            Some(game) => game_glyph(game.icon_url.as_deref(), 24., cx).into_any_element(),
            None => icon(if snapshot.display_mode() {
                "monitor"
            } else {
                "radio"
            })
            .size(px(24.))
            .into_any_element(),
        };
        let dot = match snapshot.indicator() {
            Indicator::Idle => None,
            Indicator::Active => Some(p.live),
            Indicator::Draining => Some(p.warning),
        };
        let hover = p.foreground;
        div()
            .id("recording-status")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(px(RADIUS_MD))
            .cursor_pointer()
            .text_color(if self.popover.is_open() {
                p.foreground
            } else {
                p.foreground_muted
            })
            .hover(move |style| style.text_color(hover))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.popover.toggle();
                if this.popover.is_open() {
                    this.focus.focus(window, cx);
                }
                cx.notify();
            }))
            .child(glyph)
            .when_some(dot, |this, color| {
                let pulse = snapshot.indicator() == Indicator::Active;
                this.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(color)
                        .shadow(vec![BoxShadow {
                            color,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(6.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .with_animation(
                            "recording-pulse",
                            Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                            move |dot, delta| {
                                // `animate-pulse-dot`: down to 40% halfway.
                                let dip = if pulse {
                                    1. - (2. * delta - 1.).abs()
                                } else {
                                    0.
                                };
                                dot.opacity(1. - 0.6 * dip)
                            },
                        ),
                )
            })
    }

    /// `RecordingStatusContent`, in the app's bottom-left corner.
    fn popover(
        &self,
        snapshot: &Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let mut shadow = p.floating_shadow;
        // `--floating-shadow-strong-color`.
        shadow.a = (shadow.a * 1.42).min(1.);
        let corner = point(
            px(RAIL_WIDTH + CONTENT_PADDING + 5.),
            window.viewport_size().height - px(CONTENT_PADDING),
        );
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(16.))
            .pt(px(16.))
            .pb(px(12.))
            .child(div().fs_sm().semibold().child(t("Capture with Alloy")))
            .when_some(snapshot.settings.clone(), |this, settings| {
                this.child(Switch::new("capture-enabled", settings.enabled).on_change(
                    move |enabled, window, cx| {
                        let mut next = settings.clone();
                        next.enabled = enabled;
                        state::save(next, window, cx);
                    },
                ))
            });
        let devices = snapshot.audio_devices();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .when(!snapshot.applications_audio(), |this| {
                this.child(self.audio_row(
                    "volume-2",
                    t("Audio source"),
                    RecordingAudioDeviceKind::Output,
                    &devices,
                    snapshot,
                    cx,
                ))
            })
            .child(self.audio_row(
                "mic",
                t("Microphone source"),
                RecordingAudioDeviceKind::Input,
                &devices,
                snapshot,
                cx,
            ))
            .child(capture_target(snapshot, cx))
            .child(capture_mode_button(snapshot, cx));
        let footer = div()
            .flex()
            .h(px(44.))
            .items_center()
            .border_t_1()
            .border_color(p.border)
            .px(px(8.))
            .child(
                div()
                    .id("capture-settings")
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(RADIUS_LG))
                    .fs_sm()
                    .medium()
                    .text_color(p.foreground_muted)
                    .cursor_pointer()
                    .hover({
                        let (bg, fg) = (p.surface_raised, p.foreground);
                        move |style| style.bg(bg).text_color(fg)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_popover(cx);
                        settings::open(Some(Section::Desktop), window, cx);
                    }))
                    .child(t("Capture settings"))
                    .child(icon_sized("arrow-right", 16., p.foreground_dim)),
            );
        let panel = div()
            .id("recording-popover")
            .track_focus(&self.focus)
            .occlude()
            .flex()
            .flex_col()
            .w(px(POPOVER_WIDTH))
            .overflow_hidden()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(white().opacity(0.08))
            .bg(p.surface_raised)
            .text_color(p.foreground)
            .shadow(vec![BoxShadow {
                color: shadow,
                offset: point(px(0.), px(30.)),
                blur_radius: px(80.),
                spread_radius: px(-32.),
                inset: false,
            }])
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                // A click in an open audio menu lands outside the popover.
                if !this.output_menu.is_open() && !this.input_menu.is_open() {
                    this.close_popover(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close_popover(cx);
                }
            }))
            .child(header)
            .child(body)
            .child(footer);
        deferred(
            anchored()
                .position(corner)
                .anchor(Anchor::BottomLeft)
                .child(panel),
        )
        .with_priority(1)
    }

    /// `AudioRow`: the sources of one kind, any number of them selected.
    fn audio_row(
        &self,
        icon_name: &'static str,
        label: SharedString,
        kind: RecordingAudioDeviceKind,
        devices: &[AudioDevice],
        snapshot: &Snapshot,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let options: Vec<AudioDevice> = devices
            .iter()
            .filter(|device| device.selection.kind == kind)
            .cloned()
            .collect();
        let selected: Vec<&AudioDevice> = options
            .iter()
            .filter(|device| device.selection.enabled)
            .collect();
        let mut text = audio_devices_label(&selected, snapshot.settings.is_some()).to_string();
        if selected.iter().any(|device| !device.available) {
            text = format!("{text} · {}", t("Unavailable"));
        }
        let disabled = snapshot.settings.is_none() || options.is_empty();
        let open = match kind {
            RecordingAudioDeviceKind::Output => self.output_menu.is_open(),
            RecordingAudioDeviceKind::Input => self.input_menu.is_open(),
        };
        let id = match kind {
            RecordingAudioDeviceKind::Output => "audio-output",
            RecordingAudioDeviceKind::Input => "audio-input",
        };
        let (hover_bg, hover_border) = (
            p.surface_raised.blend(p.input.opacity(0.5)),
            p.border_strong,
        );
        let toggle_kind = kind.clone();
        let trigger = div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .w_full()
            .h(px(32.))
            .px(px(12.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .fs_sm()
            .semibold()
            .when(disabled, |this| this.opacity(0.4))
            .when(!disabled, |this| {
                this.cursor_pointer()
                    .hover(move |style| style.bg(hover_bg).border_color(hover_border))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.menu_mut(&toggle_kind).toggle();
                        cx.notify();
                    }))
            })
            .child(div().min_w_0().truncate().child(text))
            .child(icon_sized("chevron-down", 16., p.foreground_dim));
        let menu = snapshot.settings.clone().filter(|_| open).map(|settings| {
            let entity = cx.entity().downgrade();
            let dismiss_kind = kind.clone();
            Menu::new(SharedString::from(format!("{id}-menu")), move |_, cx| {
                entity
                    .update(cx, |this, cx| {
                        this.menu_mut(&dismiss_kind).dismiss();
                        cx.notify();
                    })
                    .ok();
            })
            .align(MenuAlign::End)
            .min_width(AUDIO_MENU_WIDTH)
            .entries(options.iter().enumerate().map(|(index, device)| {
                MenuEntry::Custom(device_item(index, device, &settings, cx))
            }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_none()
                    .w(px(16.))
                    .text_color(p.foreground_muted)
                    .child(icon(icon_name).size(px(16.))),
            )
            .child(div().flex_1().min_w_0().fs_sm().semibold().child(label))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(192.))
                    .child(trigger)
                    .children(menu),
            )
    }
}

/// A checkbox item of an audio menu (`DropdownMenuCheckboxItem`), which
/// stays open while sources are toggled.
fn device_item(
    index: usize,
    device: &AudioDevice,
    settings: &alloy_desktop::recording_host::RecordingSettings,
    cx: &mut Context<RecordingStatus>,
) -> AnyElement {
    let p = cx.palette().clone();
    let enabled = device.selection.enabled;
    let disabled = !device.available && !enabled;
    let mut label = device.selection.label.clone();
    if !device.available {
        label = format!("{label} ({})", t("Unavailable"));
    }
    let (hover_bg, hover_fg) = (p.foreground.opacity(0.06), p.foreground);
    let toggled = device.selection.clone();
    let settings = settings.clone();
    div()
        .id(("audio-device", index))
        .relative()
        .flex()
        .items_center()
        // The panel's 2px padding and 1px border sit inside its width.
        .w(px(AUDIO_MENU_WIDTH - 6.))
        .h(px(32.))
        .pl(px(12.))
        .pr(px(32.))
        .rounded(px(RADIUS_MD))
        .fs_sm()
        .text_color(p.foreground_muted)
        .when(disabled, |this| this.opacity(0.5))
        .when(!disabled, |this| {
            this.hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                .on_click(move |_, window, cx| {
                    let mut next = settings.clone();
                    next.audio_devices = toggle_audio_device(
                        &settings.audio_devices,
                        alloy_recorder::types::RecordingAudioDeviceSelection {
                            enabled: !enabled,
                            ..toggled.clone()
                        },
                    );
                    state::save(next, window, cx);
                })
        })
        .child(div().min_w_0().truncate().child(label))
        .when(enabled, |this| {
            this.child(
                div()
                    .absolute()
                    .right(px(8.))
                    .child(icon_sized("check", 16., p.accent)),
            )
        })
        .into_any_element()
}

/// What is being captured: the display, or the detected game.
fn capture_target(snapshot: &Snapshot, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let label = snapshot.target_label();
    if snapshot.display_mode() {
        return div()
            .flex()
            .h(px(96.))
            .overflow_hidden()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(white().opacity(0.08))
            .bg(p.surface_raised.opacity(0.58))
            .child(
                div()
                    .flex()
                    .size_full()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(16.))
                    .child(icon_sized("monitor", 20., p.foreground_muted))
                    .child(
                        div()
                            .fs_sm()
                            .semibold()
                            .text_color(p.foreground_muted)
                            .child(label),
                    ),
            )
            .into_any_element();
    }
    let game = snapshot
        .status
        .as_ref()
        .and_then(|status| status.active_game_detail.as_ref());
    div()
        .flex()
        .min_h(px(48.))
        .items_center()
        .gap(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border)
        .bg(p.surface_raised.opacity(0.4))
        .px(px(12.))
        .py(px(10.))
        .child(match game {
            Some(game) => game_glyph(game.icon_url.as_deref(), 24., cx).into_any_element(),
            None => div()
                .flex_none()
                .child(icon_sized("gamepad-2", 20., p.foreground_muted))
                .into_any_element(),
        })
        .child(
            div()
                .min_w_0()
                .fs_sm()
                .semibold()
                .text_color(p.foreground_muted)
                .child(label),
        )
        .into_any_element()
}

/// `GameIcon` from `@alloy/ui`: the artwork, or a faint gamepad when it is
/// missing or still loading. Neither paints a background.
fn game_glyph(url: Option<&str>, size: f32, cx: &mut App) -> Div {
    let image = url.and_then(|url| crate::images::remote(url, cx));
    let p = cx.palette().clone();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .overflow_hidden()
        .rounded(px(RADIUS_SM))
        .text_color(p.foreground_faint)
        .child(match image {
            Some(image) => img(image)
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => icon("gamepad-2").size(px(size.min(32.))).into_any_element(),
        })
}

/// Switches between game capture and the display picker. The picker is a
/// modal, so the popover closes rather than float above its overlay.
fn capture_mode_button(snapshot: &Snapshot, cx: &mut Context<RecordingStatus>) -> impl IntoElement {
    let button = Button::new("capture-mode")
        .outline()
        .full_width()
        .icon_size(16.);
    match snapshot.settings.clone() {
        Some(settings) if settings.capture_mode == RecordingCaptureMode::Display => button
            .icon("gamepad-2")
            .label(t("Use Game Capture"))
            .on_click(move |_, window, cx| {
                let mut next = settings.clone();
                next.capture_mode = RecordingCaptureMode::Game;
                next.selected_display_id = String::new();
                state::save(next, window, cx);
            }),
        _ => button
            .icon("monitor")
            .label(t("Use Display Capture"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_popover(cx);
                display_picker::open(window, cx);
            })),
    }
}

impl Render for RecordingStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.toast_load_error(window, cx);
        let snapshot = state::snapshot(cx);
        div()
            .child(self.trigger(&snapshot, cx))
            .when(self.popover.is_open(), |this| {
                this.child(self.popover(&snapshot, window, cx))
            })
    }
}
